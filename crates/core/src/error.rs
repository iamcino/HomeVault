pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// Wrong key, or the data was changed. The two cannot be told apart.
    #[error("the data could not be decrypted")]
    Decrypt,
    #[error("the data is not in a known format")]
    Format,
    #[error("the key derivation settings are outside the accepted range")]
    KdfSettings,
    #[error("the generator settings cannot produce a password")]
    GeneratorSettings,
    #[error("the one-time code settings are not valid")]
    Totp,
    #[error("the system random number generator failed")]
    Random,
}
