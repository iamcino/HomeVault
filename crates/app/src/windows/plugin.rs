//! Windows asks for passkeys over COM. It starts the app for that when it is
//! not running.
//!
//! See <https://github.com/microsoft/webauthn>, `pluginauthenticator.idl`.

use std::{
    ffi::c_void,
    ptr::{copy_nonoverlapping, null_mut},
    slice::from_raw_parts,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use vault_agents::Result;
use vault_core::ctap;
use windows::{
    core::{
        implement, interface, IUnknown, IUnknown_Vtbl, Interface, Ref, BOOL, GUID, HRESULT, PCWSTR,
    },
    Win32::{
        Foundation::{
            CLASS_E_NOAGGREGATION, ERROR_BUSY, E_FAIL, E_INVALIDARG, E_OUTOFMEMORY, HWND,
            NTE_BAD_SIGNATURE, NTE_EXISTS, NTE_NOT_FOUND, NTE_NOT_SUPPORTED, NTE_USER_CANCELLED,
            S_OK,
        },
        Security::Cryptography::{
            NCryptFreeObject, NCryptImportKey, NCryptOpenStorageProvider, NCryptVerifySignature,
            BCRYPT_KEY_BLOB, BCRYPT_PAD_PSS, BCRYPT_PSS_PADDING_INFO, BCRYPT_PUBLIC_KEY_BLOB,
            BCRYPT_RSAPUBLIC_MAGIC, BCRYPT_SHA256_ALGORITHM, NCRYPT_FLAGS, NCRYPT_HANDLE,
            NCRYPT_KEY_HANDLE, NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG,
        },
        System::Com::{
            CoInitializeEx, CoRegisterClassObject, CoTaskMemAlloc, IClassFactory,
            IClassFactory_Impl, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, REGCLS_MULTIPLEUSE,
        },
    },
};

use super::{is_packaged, webauthn::question_key};
use crate::desk::{Cmd, PasskeyQuestion, Place, Refusal, Wish};

/// Also in the manifest of the package.
pub const CLASS: GUID = GUID::from_u128(0x5e0b5b0e_8a3c_4c0f_9f35_6d1f2a7c4b91);
/// What Windows starts the app with. From the manifest of the package.
const STARTED: &str = "-PluginActivated";
/// Far more than any site asks.
const LONGEST: u32 = 1024 * 1024;

static OPEN: AtomicBool = AtomicBool::new(false);

/// Windows shows whether the vault is open.
pub fn set_open(open: bool) {
    OPEN.store(open, Ordering::Relaxed);
}

pub fn is_wanted(args: &[String]) -> bool {
    args.iter().any(|arg| arg == STARTED)
}

#[repr(C)]
struct Request {
    window: HWND,
    transaction: GUID,
    signature_length: u32,
    signature: *const u8,
    /// 1 for CTAP2 in CBOR, the only kind there is.
    kind: i32,
    length: u32,
    bytes: *const u8,
}

#[repr(C)]
struct Response {
    length: u32,
    bytes: *mut u8,
}

#[repr(C)]
struct Cancel {
    transaction: GUID,
    signature_length: u32,
    signature: *const u8,
}

#[interface("d26bcf6f-b54c-43ff-9f06-d5bf148625f7")]
unsafe trait IPluginAuthenticator: IUnknown {
    unsafe fn make_credential(&self, request: *const Request, response: *mut Response) -> HRESULT;
    unsafe fn get_assertion(&self, request: *const Request, response: *mut Response) -> HRESULT;
    unsafe fn cancel_operation(&self, request: *const Cancel) -> HRESULT;
    unsafe fn get_lock_status(&self, status: *mut i32) -> HRESULT;
}

#[implement(IPluginAuthenticator)]
struct Authenticator(mpsc::Sender<Cmd>);

#[implement(IClassFactory)]
struct Factory(mpsc::Sender<Cmd>);

/// Takes questions until the app ends.
pub fn serve(send: mpsc::Sender<Cmd>) {
    if !is_packaged() {
        return;
    }
    thread::spawn(move || {
        let factory: IClassFactory = Factory(send).into();
        // SAFETY: this thread belongs to COM from here on, and never ends.
        let served = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .and_then(|()| {
                    CoRegisterClassObject(&CLASS, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)
                })
        };
        // Without it the app still does everything else.
        while served.is_ok() {
            thread::park();
        }
    });
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        id: *const GUID,
        object: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let made: IPluginAuthenticator = Authenticator(self.0.clone()).into();
        // SAFETY: COM gives both pointers.
        unsafe { made.query(id, object).ok() }
    }

    fn LockServer(&self, _: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IPluginAuthenticator_Impl for Authenticator_Impl {
    unsafe fn make_credential(&self, request: *const Request, response: *mut Response) -> HRESULT {
        let parse = |bytes: &[u8]| ctap::New::parse(bytes).map(Wish::New);
        // SAFETY: COM gives both pointers.
        unsafe { answer(&self.0, parse, request, response) }
    }

    unsafe fn get_assertion(&self, request: *const Request, response: *mut Response) -> HRESULT {
        let parse = |bytes: &[u8]| ctap::Get::parse(bytes).map(Wish::Get);
        // SAFETY: COM gives both pointers.
        unsafe { answer(&self.0, parse, request, response) }
    }

    unsafe fn cancel_operation(&self, request: *const Cancel) -> HRESULT {
        // SAFETY: COM gives the pointer. Stopping needs no signature: whoever
        // could call this could also close the app.
        let Some(request) = (unsafe { request.as_ref() }) else {
            return E_INVALIDARG;
        };
        let stop = Cmd::RefusePasskey(Some(request.transaction.to_u128()));
        let _ = self.0.send(stop);
        S_OK
    }

    unsafe fn get_lock_status(&self, status: *mut i32) -> HRESULT {
        // SAFETY: COM gives the pointer.
        let Some(status) = (unsafe { status.as_mut() }) else {
            return E_INVALIDARG;
        };
        *status = OPEN.load(Ordering::Relaxed).into();
        S_OK
    }
}

/// Waits until the person has decided.
///
/// # Safety
/// The pointers have to be null or good for the types they have.
unsafe fn answer(
    send: &mpsc::Sender<Cmd>,
    parse: impl Fn(&[u8]) -> vault_core::Result<Wish>,
    request: *const Request,
    response: *mut Response,
) -> HRESULT {
    // SAFETY: the caller promises it, and the lengths belong to the pointers.
    let (request, response, bytes, signature) = unsafe {
        let (Some(request), Some(response)) = (request.as_ref(), response.as_mut()) else {
            return E_INVALIDARG;
        };
        *response = Response {
            length: 0,
            bytes: null_mut(),
        };
        if request.kind != 1
            || request.bytes.is_null()
            || request.signature.is_null()
            || request.length.max(request.signature_length) > LONGEST
        {
            return E_INVALIDARG;
        }
        (
            request,
            response,
            from_raw_parts(request.bytes, request.length as usize),
            from_raw_parts(request.signature, request.signature_length as usize),
        )
    };
    // Any program can call this, but only Windows can sign.
    if question_key()
        .and_then(|key| check(&key, bytes, signature))
        .is_err()
    {
        return NTE_BAD_SIGNATURE;
    }
    let Ok(wish) = parse(bytes) else {
        return NTE_NOT_SUPPORTED;
    };
    let (sender, answered) = mpsc::channel();
    let question = PasskeyQuestion {
        wish,
        place: Place {
            window: request.window.0 as isize,
            transaction: request.transaction.to_u128(),
        },
        answer: sender,
    };
    let _ = send.send(Cmd::Passkey(question));
    let refused = |refusal| match refusal {
        Refusal::Cancelled => NTE_USER_CANCELLED,
        Refusal::Busy => ERROR_BUSY.to_hresult(),
        Refusal::Missing => NTE_NOT_FOUND,
        Refusal::Exists => NTE_EXISTS,
        Refusal::Failed => E_FAIL,
    };
    match answered.recv().unwrap_or(Err(Refusal::Failed)) {
        Err(refusal) => refused(refusal),
        // SAFETY: COM frees this memory, and it is as long as the answer.
        Ok(answer) => unsafe {
            let copy = CoTaskMemAlloc(answer.len()).cast::<u8>();
            if copy.is_null() {
                return E_OUTOFMEMORY;
            }
            copy_nonoverlapping(answer.as_ptr(), copy, answer.len());
            *response = Response {
                length: answer.len() as u32,
                bytes: copy,
            };
            S_OK
        },
    }
}

/// Whether the owner of `key` signed `bytes`.
fn check(key: &[u8], bytes: &[u8], signature: &[u8]) -> Result<()> {
    struct Owned(NCRYPT_HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: nobody else frees it.
            let _ = unsafe { NCryptFreeObject(self.0) };
        }
    }
    let kind = key.first_chunk::<4>().ok_or("this is not a key")?;
    let is_rsa = u32::from_le_bytes(*kind) == BCRYPT_RSAPUBLIC_MAGIC.0;
    if key.len() < size_of::<BCRYPT_KEY_BLOB>() {
        return Err("this is not a key".into());
    }
    let padding = BCRYPT_PSS_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
        cbSalt: 32,
    };
    let hash = ctap::digest(bytes);
    // SAFETY: all pointers live longer than the calls.
    unsafe {
        let mut provider = NCRYPT_PROV_HANDLE::default();
        NCryptOpenStorageProvider(&mut provider, PCWSTR::null(), 0)?;
        let _provider = Owned(provider.into());
        let mut public = NCRYPT_KEY_HANDLE::default();
        NCryptImportKey(
            provider,
            None,
            BCRYPT_PUBLIC_KEY_BLOB,
            None,
            &mut public,
            key,
            NCRYPT_SILENT_FLAG,
        )?;
        let _public = Owned(public.into());
        let (padding, flags) = match is_rsa {
            true => (
                Some((&raw const padding).cast()),
                NCRYPT_FLAGS(BCRYPT_PAD_PSS.0),
            ),
            false => (None, NCRYPT_FLAGS(0)),
        };
        NCryptVerifySignature(public, padding, &hash, signature, flags)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Cryptography::{
        NCryptCreatePersistedKey, NCryptExportKey, NCryptFinalizeKey, NCryptSignHash,
        CERT_KEY_SPEC, MS_KEY_STORAGE_PROVIDER, NCRYPT_ECDSA_P256_ALGORITHM,
    };

    /// Signs the way Windows does, with a key that only this test has.
    fn sign(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (mut key, mut signature) = (vec![0; 512], vec![0; 512]);
        let mut length = 0;
        // SAFETY: all pointers live longer than the calls.
        unsafe {
            let mut provider = NCRYPT_PROV_HANDLE::default();
            NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0).unwrap();
            let mut pair = NCRYPT_KEY_HANDLE::default();
            NCryptCreatePersistedKey(
                provider,
                &mut pair,
                NCRYPT_ECDSA_P256_ALGORITHM,
                PCWSTR::null(),
                CERT_KEY_SPEC(0),
                NCRYPT_FLAGS(0),
            )
            .unwrap();
            NCryptFinalizeKey(pair, NCRYPT_FLAGS(0)).unwrap();
            NCryptExportKey(
                pair,
                None,
                BCRYPT_PUBLIC_KEY_BLOB,
                None,
                Some(&mut key),
                &mut length,
                NCRYPT_FLAGS(0),
            )
            .unwrap();
            key.truncate(length as usize);
            let hash = ctap::digest(bytes);
            NCryptSignHash(
                pair,
                None,
                &hash,
                Some(&mut signature),
                &mut length,
                NCRYPT_FLAGS(0),
            )
            .unwrap();
            signature.truncate(length as usize);
        }
        (key, signature)
    }

    #[test]
    fn only_what_windows_signed_counts() {
        let (key, signature) = sign(b"a request");
        check(&key, b"a request", &signature).unwrap();
        assert!(check(&key, b"another one", &signature).is_err());
        let (other, _) = sign(b"a request");
        assert!(check(&other, b"a request", &signature).is_err());
        assert!(check(&[], b"a request", &signature).is_err());
    }

    #[test]
    fn a_program_that_is_not_windows_gets_no_passkey() {
        let (send, asked) = mpsc::channel();
        let plugin: IPluginAuthenticator = Authenticator(send).into();
        let (bytes, signature) = ([0xa0], [0; 64]);
        let request = Request {
            window: HWND::default(),
            transaction: GUID::zeroed(),
            signature_length: 64,
            signature: signature.as_ptr(),
            kind: 1,
            length: 1,
            bytes: bytes.as_ptr(),
        };
        let mut response = Response {
            length: 7,
            bytes: null_mut(),
        };
        // SAFETY: all pointers live longer than the calls.
        unsafe {
            let refused = plugin.get_assertion(&request, &mut response);
            assert_eq!(refused, NTE_BAD_SIGNATURE);
            let refused = plugin.make_credential(std::ptr::null(), &mut response);
            assert_eq!(refused, E_INVALIDARG);
        }
        assert_eq!(response.length, 0);
        assert!(asked.try_recv().is_err());
    }
}
