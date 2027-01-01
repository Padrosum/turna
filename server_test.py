"""Docker'daki geçici Prosody sunucusunda uçtan uca sınama. Yalnız bu makineden erişilir.

python3 server_test.py          testleri çalıştırır
python3 server_test.py serve    elle deneme için sunucuyu açık tutar (ada, efe, can / test-only)
"""
import os, socket, subprocess, sys, tempfile, time
from pathlib import Path

IMAGE = 'turna-prosody-test'
run = lambda *a, **k: subprocess.run(a, check=True, **k)
quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


serve = sys.argv[1:] == ['serve']
run('docker', 'build', '-q', '-t', IMAGE, '-', input=b'''FROM debian:trixie-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends prosody lua-unbound >/dev/null
''', stdout=subprocess.DEVNULL)
name = f'turna-test-{os.getpid()}'
with tempfile.TemporaryDirectory() as tmp:
    d = Path(tmp)
    d.chmod(0o755)
    pem, key = d / 'localhost.pem', d / 'localhost.key'
    run('openssl', 'req', '-newkey', 'rsa:2048', '-nodes', '-x509', '-days', '2', '-subj', '/CN=localhost',
        '-addext', 'subjectAltName=DNS:localhost', '-addext', 'basicConstraints=critical,CA:FALSE',
        '-keyout', key, '-out', pem, **quiet)
    key.chmod(0o644)
    xmpp, http = (5222, 5280) if serve else (port(), port())
    (d / 'prosody.cfg.lua').write_text(f'''
daemonize = false
log = {{ warn = "*console" }}
interfaces = {{ "*" }}
http_interfaces = {{ "*" }}
http_default_host = "upload.localhost"
modules_enabled = {{ "roster", "saslauth", "tls", "disco", "ping", "pep", "bookmarks", "offline", "smacks", "presence", "message", "iq" }}
modules_disabled = {{ "s2s" }}
c2s_require_encryption = true
authentication = "internal_hashed"
certificates = "/etc/prosody/certs"
VirtualHost "localhost"
  ssl = {{ certificate = "/test/localhost.pem", key = "/test/localhost.key" }}
  disco_items = {{ {{ "rooms.localhost" }}, {{ "upload.localhost" }} }}
Component "rooms.localhost" "muc"
Component "upload.localhost" "http_file_share"
  http_external_url = "http://{'10.0.2.2' if serve else '127.0.0.1'}:{http}/"
  http_file_share_access = {{ "localhost" }}
''')
    start = ' && '.join([f'prosodyctl --config /test/prosody.cfg.lua register {u} localhost test-only'
                         for u in ('ada', 'efe', 'can')] + ['exec prosody --config /test/prosody.cfg.lua'])
    run('docker', 'run', '-d', '--name', name, '--user', 'prosody', '-v', f'{d}:/test:ro',
        '-p', f'127.0.0.1:{xmpp}:5222', '-p', f'127.0.0.1:{http}:5280', IMAGE, 'sh', '-c', start,
        stdout=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                with socket.create_connection(('127.0.0.1', xmpp), 1) as s:
                    s.settimeout(1)
                    s.sendall(b"<stream:stream to='localhost' xmlns='jabber:client' "
                              b"xmlns:stream='http://etherx.jabber.org/streams' version='1.0'>")
                    if s.recv(64):
                        break
            except OSError:
                pass
            time.sleep(.2)
        else:
            raise SystemExit('Prosody açılmadı')
        if serve:
            print(f'127.0.0.1:{xmpp} hazır. Sertifika: {pem}', flush=True)
            while True:
                time.sleep(60)
        env = dict(os.environ, SSL_CERT_FILE=str(pem), TURNA_TEST_ENDPOINT=f'127.0.0.1:{xmpp}',
                   TURNA_TEST_CONTAINER=name)
        run('cargo', 'test', '--lib', '--features', 'tls-test', 'server_test', '--', '--nocapture', env=env)
    except BaseException:
        if not serve:
            subprocess.run(['docker', 'logs', '--tail', '40', name])
        raise
    finally:
        run('docker', 'rm', '-f', name, **quiet)
