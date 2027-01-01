"""server_test.py için bağımsız OMEMO istemcisi. Gelen şifreli mesajı şifreli yankılar."""
import asyncio, logging, ssl, sys
from omemo.storage import Just, Nothing, Storage
from slixmpp import ClientXMPP
from slixmpp.plugins import register_plugin
from slixmpp_omemo import XEP_0384

LEGACY = 'eu.siacs.conversations.axolotl'


class Memory(Storage):
    def __init__(self):
        super().__init__()
        self.data = {}

    async def _load(self, key):
        return Just(self.data[key]) if key in self.data else Nothing()

    async def _store(self, key, value):
        self.data[key] = value

    async def _delete(self, key):
        self.data.pop(key, None)


class Omemo(XEP_0384):
    default_config = {'fallback_message': 'OMEMO'}

    def plugin_init(self):
        self.memory = Memory()
        super().plugin_init()

    storage = property(lambda self: self.memory)
    _btbv_enabled = property(lambda self: True)

    async def _devices_blindly_trusted(self, devices, identifier):
        pass

    async def _prompt_manual_trust(self, devices, identifier):
        raise RuntimeError('beklenmeyen güven sorusu')


register_plugin(Omemo)


class Bot(ClientXMPP):
    def __init__(self):
        super().__init__('bot@localhost', 'test-only')
        for plugin in ('xep_0030', 'xep_0045', 'xep_0060', 'xep_0163', 'xep_0280', 'xep_0334', 'xep_0380'):
            self.register_plugin(plugin)
        self.register_plugin('xep_0384', module=sys.modules['__main__'])
        self.ssl_context.load_verify_locations('/test/localhost.pem')
        self.add_event_handler('session_start', self.begin)
        self.add_event_handler('message', self.reply)
        self.add_event_handler('groupchat_invite', self.invited)

    async def begin(self, _):
        self.send_presence()
        await self.get_roster()
        print('hazır', flush=True)

    async def invited(self, message):
        await self.plugin['xep_0045'].join_muc_wait(message['from'], 'bot', maxstanzas=0)

    async def reply(self, message):
        group = message['type'] == 'groupchat'
        if (group and message['from'].resource == 'bot') or not self.plugin['xep_0384'].is_encrypted(message):
            return
        plain, _ = await self.plugin['xep_0384'].decrypt_message(message)
        if not plain['body']:
            return
        room = message['from'].bare
        out = self.make_message(mto=room, mtype=message['type'], mbody='yankı: ' + plain['body'])
        people = {message['from'].bare}
        if group:
            muc = self.plugin['xep_0045']
            jids = (muc.get_jid_property(room, n, 'jid') for n in muc.get_roster(room))
            people = {type(self.boundjid)(j) for j in jids if j}
            people = {type(self.boundjid)(j.bare) for j in people if j.bare != self.boundjid.bare}
        else:
            people = {type(self.boundjid)(p) for p in people}
        sealed, errors = await self.plugin['xep_0384'].encrypt_message(out, people)
        if errors or sealed.xml.find('{%s}encrypted' % LEGACY) is None:
            print('şifrelenemedi', errors, flush=True)
        sealed.send()


logging.basicConfig(level=logging.WARNING)
bot = Bot()
bot.connect('127.0.0.1', 5222)
asyncio.get_event_loop().run_forever()
