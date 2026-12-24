# Holds the server that the release carries. Nothing is built here.
FROM gcr.io/distroless/cc-debian12:nonroot
ARG TARGETARCH
COPY $TARGETARCH/vault-server /usr/local/bin/vault-server
COPY LICENSE /LICENSE
# A volume takes the owner of the folder that it covers.
COPY --chown=65532:65532 empty /data
ENV HOME_VAULT_DATA=/data HOME_VAULT_ADDR=0.0.0.0:8770
VOLUME /data
EXPOSE 8770
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/vault-server"]
