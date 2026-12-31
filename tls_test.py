"""Only loopback, disposable certificate and synthetic account."""
import os, ssl, subprocess, socket, tempfile, re
from pathlib import Path
with tempfile.TemporaryDirectory() as tmp, socket.socket() as listener:
    pem = str(Path(tmp)/'localhost.pem')
    key = str(Path(tmp)/'localhost.key')
    subprocess.run(['openssl','req','-newkey','rsa:2048','-nodes','-x509','-days','1','-subj','/CN=localhost','-addext','subjectAltName=DNS:localhost','-addext','basicConstraints=critical,CA:FALSE','-keyout',key,'-out',pem],check=True,stderr=subprocess.DEVNULL)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(pem,key)
    listener.bind(('127.0.0.1',0))
    listener.listen()
    env=dict(os.environ,SSL_CERT_FILE=pem,TURNA_TEST_ENDPOINT=f'127.0.0.1:{listener.getsockname()[1]}')
    subprocess.run(['cargo','test','--release','--lib','--features','tls-test','--no-run'],check=True)
    with subprocess.Popen(['cargo','test','--release','--lib','--features','tls-test'],env=env) as test:
        listener.settimeout(18)
        sock,_=listener.accept()
        sock.settimeout(8)
        def send(text):
            sock.sendall(text.encode())
        def read(pattern):
            buf=b''
            while not re.search(pattern,buf):
                data=sock.recv(16384)
                assert data,buf
                buf+=data
            return buf
        def start(features):
            read(b'<stream:stream[^>]*>')
            send("<stream:stream from='localhost' id='s1' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams' version='1.0'><stream:features>"+features+"</stream:features>")
        start("<starttls xmlns='urn:ietf:params:xml:ns:xmpp-tls'><required/></starttls>")
        read(b'<starttls[^>]*>')
        send("<proceed xmlns='urn:ietf:params:xml:ns:xmpp-tls'/>")
        sock=ctx.wrap_socket(sock,server_side=True)
        start("<mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>PLAIN</mechanism></mechanisms>")
        read(b'</auth>')
        send("<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>")
        start("<bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/>")
        bind=read(b'</iq>')
        ident=re.search(rb"""id=['"]([^'"]+)""",bind)[1].decode()
        send(f"<iq type='result' id='{ident}'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>test@localhost/turna</jid></bind></iq>")
        assert b'contacts' in read(b'<presence')
        send("<iq type='result' id='contacts'><query xmlns='jabber:iq:roster'><item jid='ada@localhost' name='Ada'/></query></iq><message from='ada@localhost/phone' type='chat'><body>Çay &amp; kahve?</body></message>")
        reply=read(b'</message>')
        assert 'Çay &lt;3' in reply.decode() and b'ada@localhost' in reply,reply
        send("<message from='ada@localhost/phone' type='chat'><body>Tamam</body></message>")
        assert test.wait(timeout=10)==0
        sock.close()
