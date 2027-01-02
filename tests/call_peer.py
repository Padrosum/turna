"""server_test.py için bağımsız arama istemcisi: slixmpp ile sinyalleşme, aiortc ile WebRTC.

Arayanı yanıtlar. "ara" yazana kendisi arar. "izle" yazana görüntülü.
Karşıdan ses gelince "duydum", hareketli görüntü gelince "gördüm" yazar.
"""
import asyncio, fractions, logging, math, uuid
import xml.etree.ElementTree as ET
import numpy as np
from aiortc import RTCPeerConnection, RTCRtpSender, RTCSessionDescription
from aiortc.contrib.media import MediaStreamError
from aiortc.mediastreams import AudioStreamTrack, VideoStreamTrack
from aiortc.rtcdtlstransport import RTCDtlsTransport
from aiortc.sdp import candidate_from_sdp
from av import AudioFrame, VideoFrame
from slixmpp import ClientXMPP
from slixmpp.xmlstream.handler import CoroutineCallback
from slixmpp.xmlstream.matcher import MatchXPath

ASK = '{urn:xmpp:jingle-message:0}'
J = '{urn:xmpp:jingle:1}'
RTP = '{urn:xmpp:jingle:apps:rtp:1}'
ICE = '{urn:xmpp:jingle:transports:ice-udp:1}'
FB = '{urn:xmpp:jingle:apps:rtp:rtcp-fb:0}'
SOURCE = '{urn:xmpp:jingle:apps:rtp:ssma:0}'
DTLS = '{urn:xmpp:jingle:apps:dtls:0}'


async def write_ssl(self):
    """aiortc 1.14, OpenSSL 4'ün uzun el sıkışmasını kaydın ortasından böler. Burada kayıt sınırından bölünür."""
    data = b''
    try:
        while part := self._ssl.bio_read(65536):
            data += part
    except Exception:
        pass
    packet = b''
    while data:
        size = 13 + int.from_bytes(data[11:13], 'big')
        if packet and len(packet) + size > 1200:
            await self.transport._send(packet)
            packet = b''
        packet, data = packet + data[:size], data[size:]
    if packet:
        await self.transport._send(packet)


RTCDtlsTransport._write_ssl = write_ssl


class Tone(AudioStreamTrack):
    def __init__(self):
        super().__init__()
        self.at = 0

    async def recv(self):
        if self.at:
            await asyncio.sleep(0.02)
        t = (np.arange(960) + self.at) / 48000
        pcm = sum(np.sin(2 * math.pi * 150 * k * t) / k for k in range(1, 9)) * 6000
        frame = AudioFrame.from_ndarray(pcm.astype(np.int16).reshape(1, -1), 's16', 'mono')
        frame.sample_rate, frame.pts, frame.time_base = 48000, self.at, fractions.Fraction(1, 48000)
        self.at += 960
        return frame


class Stripe(VideoStreamTrack):
    """Mavi zeminde kayan parlak şerit."""
    async def recv(self):
        pts, base = await self.next_timestamp()
        rgb = np.zeros((240, 320, 3), np.uint8)
        rgb[:] = (20, 30, 200)
        at = pts // 3000 * 8 % 280
        rgb[:, at:at + 40] = 230
        frame = VideoFrame.from_ndarray(rgb, 'rgb24')
        frame.pts, frame.time_base = pts, base
        return frame


def to_xml(sdp, action, sid, names):
    jingle = ET.Element(J + 'jingle', action=action, sid=sid)
    head, *parts = sdp.replace('\r', '').split('\nm=')
    for name, part in zip(names, parts):
        lines = part.split('\n')
        find = lambda key: next(l[len(key):] for l in lines + head.split('\n') if l.startswith(key))
        content = ET.SubElement(jingle, J + 'content', creator='initiator', name=name)
        description = ET.SubElement(content, RTP + 'description', media=part.split(' ')[0])
        for line in lines:
            if line.startswith('a=rtpmap:'):
                kind, codec = line[9:].split(' ')
                codec, rate, *channels = codec.split('/')
                more = {'channels': channels[0]} if channels else {}
                it = ET.SubElement(description, RTP + 'payload-type', id=kind, name=codec, clockrate=rate, **more)
                for other in lines:
                    if other.startswith(f'a=fmtp:{kind} '):
                        for pair in other.split(' ', 1)[1].split(';'):
                            key, _, value = pair.partition('=')
                            ET.SubElement(it, RTP + 'parameter', name=key, value=value)
                    if other.startswith(f'a=rtcp-fb:{kind} '):
                        what, *sub = other.split(' ')[1:]
                        ET.SubElement(it, FB + 'rtcp-fb', type=what, **({'subtype': sub[0]} if sub else {}))
        ssrc = next((l[7:].split(' ') for l in lines if l.startswith('a=ssrc:')), None)
        if ssrc and not Bot.silent:
            source = ET.SubElement(description, SOURCE + 'source', ssrc=ssrc[0])
            ET.SubElement(source, SOURCE + 'parameter', name='cname', value=ssrc[1].removeprefix('cname:'))
        ET.SubElement(description, RTP + 'rtcp-mux')
        transport = ET.SubElement(content, ICE + 'transport', ufrag=find('a=ice-ufrag:'), pwd=find('a=ice-pwd:'))
        print_ = ET.SubElement(transport, DTLS + 'fingerprint', hash='sha-256', setup=find('a=setup:'))
        print_.text = find('a=fingerprint:sha-256 ')
        for line in lines:
            if line.startswith('a=candidate:'):
                w = line[12:].split(' ')
                ET.SubElement(transport, ICE + 'candidate', id=uuid.uuid4().hex, foundation=w[0], component=w[1],
                              protocol=w[2].lower(), priority=w[3], ip=w[4], port=w[5], type=w[7], generation='0')
    return jingle


def to_sdp(jingle, both=False):
    contents = jingle.findall(J + 'content')
    mids = ' '.join(str(n) for n in range(len(contents)))
    out = ['v=0', 'o=- 1 1 IN IP4 0.0.0.0', 's=-', 't=0 0', f'a=group:BUNDLE {mids}']
    for mid, content in enumerate(contents):
        description, transport = content.find(RTP + 'description'), content.find(ICE + 'transport')
        print_ = transport.find(DTLS + 'fingerprint')
        media = description.get('media')
        want = {'audio': 'opus', 'video': 'H264'}[media]
        it = next(p for p in description.iter(RTP + 'payload-type') if p.get('name') == want)
        kind = it.get('id')
        settings = ';'.join(f"{p.get('name')}={p.get('value')}" for p in it.iter(RTP + 'parameter'))
        out += [f'm={media} 9 UDP/TLS/RTP/SAVPF {kind}', 'c=IN IP4 0.0.0.0', f'a=mid:{mid}', 'a=sendrecv', 'a=rtcp-mux',
                f"a=ice-ufrag:{transport.get('ufrag')}", f"a=ice-pwd:{transport.get('pwd')}",
                f'a=fingerprint:sha-256 {print_.text}', f"a=setup:{print_.get('setup')}",
                f"a=rtpmap:{kind} {want}/{'48000/2' if media == 'audio' else '90000'}", f'a=fmtp:{kind} {settings}']
        for reply in it.iter(FB + 'rtcp-fb'):
            out.append(f"a=rtcp-fb:{kind} {reply.get('type')} {reply.get('subtype', '')}".strip())
    if both and len(contents) == 1:
        # Karşı tarafın almadığı görüntü, kapısı 0 olan bölümle yazılır.
        out += ['m=video 0 UDP/TLS/RTP/SAVPF 97', 'c=IN IP4 0.0.0.0', 'a=mid:1', 'a=inactive', 'a=rtcp-mux',
                *(l for l in out if l.startswith(('a=ice-', 'a=fingerprint', 'a=setup'))),
                'a=rtpmap:97 H264/90000', 'a=fmtp:97 packetization-mode=1;profile-level-id=42e01f']
    return '\r\n'.join(out + [''])


def candidates(jingle):
    for c in jingle.iter(ICE + 'candidate'):
        g = c.get
        found = candidate_from_sdp(f"{g('foundation')} {g('component')} {g('protocol')} {g('priority')} "
                                   f"{g('ip')} {g('port')} typ {g('type')}")
        found.sdpMid = '0'
        yield found


class Bot(ClientXMPP):
    # Akış numaralarını bildirmeyen istemci gibi davranır.
    silent = False
    def __init__(self):
        super().__init__('bot@localhost', 'test-only')
        self.ssl_context.load_verify_locations('/test/localhost.pem')
        self.pc = self.peer = self.sid = None
        self.names, self.early, self.video = ['0'], [], False
        self.add_event_handler('session_start', self.begin)
        self.register_handler(CoroutineCallback(
            'jingle', MatchXPath('{jabber:client}iq/' + J + 'jingle'), self.jingle))
        self.register_handler(CoroutineCallback('ring', MatchXPath('{jabber:client}message'), self.message_in))

    async def begin(self, _):
        self.send_presence()
        print('hazır', flush=True)

    def ring(self, to, name, *children):
        msg = self.make_message(mto=to, mtype='chat')
        note = ET.Element(ASK + name, id=self.sid)
        note.extend(children)
        msg.append(note)
        msg.send()

    def connect_media(self):
        self.pc = RTCPeerConnection()
        self.pc.addTrack(Tone())
        if self.video:
            self.pc.addTrack(Stripe())
            # Yalnız H.264, Turna'nın konuştuğu tür.
            kinds = [c for c in RTCRtpSender.getCapabilities('video').codecs if c.mimeType == 'video/H264']
            self.pc.getTransceivers()[1].setCodecPreferences(kinds)

        @self.pc.on('track')
        def heard(track):
            asyncio.ensure_future(self.listen(track) if track.kind == 'audio' else self.look(track))

    async def listen(self, track):
        loud = 0
        try:
            while loud < 75:
                pcm = (await track.recv()).to_ndarray().astype(float)
                loud += math.sqrt((pcm ** 2).mean()) > 300
        except MediaStreamError:
            return
        self.send_message(mto=self.peer.bare, mbody='duydum', mtype='chat')

    async def look(self, track):
        last, moved = None, 0
        try:
            while moved < 20:
                rgb = (await track.recv()).to_ndarray(format='rgb24').astype(float)
                moved += last is not None and last.shape == rgb.shape and abs(rgb - last).mean() > 2
                last = rgb
        except MediaStreamError:
            return
        self.send_message(mto=self.peer.bare, mbody='gördüm', mtype='chat')

    async def send_jingle(self, payload):
        iq = self.make_iq_set(ito=self.peer)
        iq.append(payload)
        await iq.send()

    async def message_in(self, msg):
        for note in msg.xml:
            name = note.tag.removeprefix(ASK)
            if name == note.tag:
                continue
            if name == 'propose':
                self.peer, self.sid = msg['from'], note.get('id')
                self.video = any(d.get('media') == 'video' for d in note)
                self.ring(self.peer, 'ringing')
                self.ring(self.peer, 'proceed')
            elif name == 'proceed' and note.get('id') == self.sid:
                self.peer = msg['from']
                self.connect_media()
                await self.pc.setLocalDescription(await self.pc.createOffer())
                await self.send_jingle(to_xml(self.pc.localDescription.sdp, 'session-initiate', self.sid, ['ses-1', 'goruntu-1']))
        if msg['body'] == 'numarasız':
            Bot.silent = True
            self.send_message(mto=msg['from'].bare, mbody='tamam', mtype='chat')
        if msg['body'] in ('ara', 'izle'):
            self.sid, self.video = uuid.uuid4().hex, msg['body'] != 'ara'
            self.ring(msg['from'].bare, 'propose', *(ET.Element(RTP + 'description', media=m)
                                                     for m in ('audio', 'video')[:1 + self.video]))

    async def jingle(self, iq):
        jingle = iq.xml.find(J + 'jingle')
        iq.reply().send()
        if jingle.get('sid') != self.sid or iq['from'] != self.peer:
            return
        action = jingle.get('action')
        if action == 'session-initiate':
            self.names = [c.get('name') for c in jingle.findall(J + 'content')]
            self.connect_media()
            await self.pc.setRemoteDescription(RTCSessionDescription(to_sdp(jingle), 'offer'))
            await self.pc.setLocalDescription(await self.pc.createAnswer())
            await self.send_jingle(to_xml(self.pc.localDescription.sdp, 'session-accept', self.sid, self.names))
        elif action == 'session-accept':
            await self.pc.setRemoteDescription(RTCSessionDescription(to_sdp(jingle, self.video), 'answer'))
        elif action == 'session-terminate':
            await self.pc.close()
            self.pc = None
            self.send_message(mto=self.peer.bare, mbody='kapandı', mtype='chat')
            return
        for c in candidates(jingle):
            self.early.append(c)
        if self.pc and self.pc.remoteDescription:
            for c in self.early:
                await self.pc.addIceCandidate(c)
            self.early = []


logging.basicConfig(level=logging.WARNING)
bot = Bot()
bot.connect('127.0.0.1', 5222)
asyncio.get_event_loop().run_forever()
