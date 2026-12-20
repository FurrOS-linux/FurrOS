#!/bin/bash
# Injected into a QEMU guest with a private mount and network namespace.
set -eu
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(readlink /proc/self/ns/mnt)" != "$(readlink /proc/1/ns/mnt)"
test "$(readlink /proc/self/ns/net)" != "$(readlink /proc/1/ns/net)"
test "$(ip -o link | wc -l)" = 1
test -d web
cat /etc/hosts > local-hosts
printf '\n127.0.0.1 furros.xyz furros.ru furros.online github.com\n' >> local-hosts
mount --bind local-hosts /etc/hosts
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -x509 -sha256 -nodes -days 1 \
    -subj '/CN=localhost' \
    -addext "subjectAltName=IP:127.0.0.1,DNS:furros.xyz,DNS:furros.online,DNS:furros.ru,DNS:github.com" \
    -keyout tls.key -out tls.crt 2>/dev/null
bundle=$(readlink -f /etc/ssl/certs/ca-certificates.crt)
cat "$bundle" tls.crt > local-ca
mount --bind local-ca "$bundle"

# Never give the old .db a 304 alongside the new .sig. Keep the fixture on
# loopback, and do not serve the test CA private key or the migration script.
python3 - > requests.log 2>&1 <<'SERVER' &
import functools, http.server, pathlib, ssl
class Handler(http.server.SimpleHTTPRequestHandler):
    # Keep TLS alive between APT requests, including metadata fallbacks.
    protocol_version = "HTTP/1.1"

    def send_head(self):
        del self.headers["If-Modified-Since"]
        return super().send_head()

    def send_header(self, key, value):
        # libcurl can discard a 200 response when the installed index has
        # a later timestamp. Match the configuration on the public mirrors.
        if key.lower() == "last-modified" and self.path.endswith(
                ("/furros.db", "/furros.db.sig", "/furros.files", "/furros.files.sig")):
            return
        super().send_header(key, value)

context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain("tls.crt", "tls.key")
with http.server.ThreadingHTTPServer(("127.0.0.1", 443), functools.partial(Handler, directory="web")) as server:
    server.socket = context.wrap_socket(server.socket, server_side=True)
    pathlib.Path("ready").touch()
    server.serve_forever()
SERVER
server=$!
cleanup_feed() {
    tail -12 requests.log
    kill "$server" 2>/dev/null || true
    if declare -F cleanup_apt >/dev/null; then cleanup_apt; fi
}
trap cleanup_feed EXIT
for i in {1..100}; do test ! -f ready || break; sleep .1; done
test -e ready
