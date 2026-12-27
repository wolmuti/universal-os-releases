#!/usr/bin/env python3
"""Mouse, tastiera e cuffie Bluetooth finti (bumble), collegati a btvirt.

    cose.py mouse|tasti|tastiera|cuffie [chiavi.json]
mouse: basso consumo, si abbina da solo. tasti: tastiera a basso consumo, vuole il numero scritto.
tastiera: classica (btvirt simula solo il confronto dei numeri). cuffie: classiche, scrivono il suono ricevuto in /tmp/cuffie.sbc.
Comandi da stdin: muovi, clic, scrivi, staccati, chiama (si ricollegano da sole)."""
import asyncio, logging, os, struct, sys
from bumble import a2dp, avdtp, hid, sdp
from bumble.core import BT_BR_EDR_TRANSPORT, BT_L2CAP_PROTOCOL_ID, UUID, AdvertisingData, BT_HUMAN_INTERFACE_DEVICE_SERVICE, BT_HIDP_PROTOCOL_ID
from bumble.device import Device, DeviceConfiguration
from bumble.gatt import *
from bumble.hci import Address
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport import open_transport

COSA = sys.argv[1]
KEYS = bytes.fromhex('05010906a101850105071 9e029e71500250175019508810295017508810195067508150025650507190029658100c0'.replace(' ', ''))
MOUSE = bytes.fromhex('05010902a10185020901a1000509190129031500250195037501810295017505810105010930093109381581257f750895038106c0c0')
CONS = bytes.fromhex('050c0901a1018503150026ff031900 2aff03751095018100c0'.replace(' ', ''))


class Delegato(PairingDelegate):
    async def get_number(self):
        print('scrivi il numero:', flush=True)
        return int(await linee.get())

    async def confirm(self, auto=False):
        print('confermo', auto, flush=True); return True

    async def compare_numbers(self, n, digits):
        print('numero', n, flush=True); return True


linee = asyncio.Queue()


async def main():
    t = await open_transport('unix:/tmp/bt-server-bredrle')
    le = COSA in ('mouse', 'tasti')
    c = DeviceConfiguration()
    c.name = {'mouse': 'Mouse Prova', 'tasti': 'Tasti Prova', 'tastiera': 'Tastiera Prova', 'cuffie': 'Cuffie Prova'}[COSA]
    c.keystore = 'JsonKeyStore:' + sys.argv[2] if len(sys.argv) > 2 else None
    c.classic_enabled, c.le_enabled = not le, le
    c.class_of_device = {'mouse': 0x2580, 'tasti': 0, 'tastiera': 0x2540, 'cuffie': 0x240418}[COSA]
    if le: c.address = Address('F0:F1:F2:F3:F4:F5' if COSA == 'mouse' else 'C0:F1:F2:F3:F4:F6')
    dev = Device.from_config_with_hci(c, t.source, t.sink)
    io = PairingDelegate.KEYBOARD_INPUT_ONLY if COSA == 'tasti' else PairingDelegate.DISPLAY_OUTPUT_AND_YES_NO_INPUT if COSA == 'tastiera' else PairingDelegate.NO_OUTPUT_NO_INPUT
    dev.pairing_config_factory = lambda _: PairingConfig(sc=True, mitm=COSA.startswith('tast'), bonding=True, delegate=Delegato(io))
    con = {}
    dev.on('connection', lambda k: (con.update(k=k), print('collegato', k.peer_address, flush=True), k.on('disconnection', lambda r: print('scollegato', r, flush=True)), k.on('pairing', lambda *_: print('abbinato', flush=True)), k.on('pairing_failure', lambda r: print('non abbinato', r, flush=True))))
    if le:
        rep = {}
        def rapp(n, k):
            rep[n] = Characteristic(GATT_REPORT_CHARACTERISTIC, Characteristic.Properties.READ | Characteristic.Properties.NOTIFY, Characteristic.READ_REQUIRES_ENCRYPTION, bytes(k), [Descriptor(GATT_REPORT_REFERENCE_DESCRIPTOR, Descriptor.READABLE, bytes([n, 1]))])
            return rep[n]
        dev.add_service(Service(GATT_DEVICE_INFORMATION_SERVICE, [Characteristic(GATT_MANUFACTURER_NAME_STRING_CHARACTERISTIC, Characteristic.Properties.READ, Characteristic.READABLE, b'Prova')]))
        dev.add_service(Service(GATT_HUMAN_INTERFACE_DEVICE_SERVICE, [
            Characteristic(GATT_PROTOCOL_MODE_CHARACTERISTIC, Characteristic.Properties.READ | Characteristic.Properties.WRITE_WITHOUT_RESPONSE, Characteristic.READABLE, b'\1'),
            Characteristic(GATT_HID_INFORMATION_CHARACTERISTIC, Characteristic.Properties.READ, Characteristic.READABLE, b'\x11\1\0\2'),
            Characteristic(GATT_HID_CONTROL_POINT_CHARACTERISTIC, Characteristic.WRITE_WITHOUT_RESPONSE, Characteristic.WRITEABLE),
            Characteristic(GATT_REPORT_MAP_CHARACTERISTIC, Characteristic.Properties.READ, Characteristic.READ_REQUIRES_ENCRYPTION, KEYS + MOUSE + CONS),
            rapp(1, 8), rapp(2, 4), rapp(3, 2)]))
        dev.advertising_data = bytes(AdvertisingData([(AdvertisingData.COMPLETE_LOCAL_NAME, c.name.encode()), (AdvertisingData.INCOMPLETE_LIST_OF_16_BIT_SERVICE_CLASS_UUIDS, bytes(GATT_HUMAN_INTERFACE_DEVICE_SERVICE)), (AdvertisingData.APPEARANCE, struct.pack('<H', 0x03C2 if COSA == 'mouse' else 0x03C1)), (AdvertisingData.FLAGS, b'\6')]))
        async def manda(n, d): await dev.notify_subscribers(rep[n], d)
    elif COSA == 'tastiera':
        D = sdp.DataElement; A = sdp.ServiceAttribute
        dev.sdp_service_records = {0x10002: [
            A(0, D.unsigned_integer_32(0x10002)), A(1, D.sequence([D.uuid(BT_HUMAN_INTERFACE_DEVICE_SERVICE)])),
            A(4, D.sequence([D.sequence([D.uuid(BT_L2CAP_PROTOCOL_ID), D.unsigned_integer_16(17)]), D.sequence([D.uuid(BT_HIDP_PROTOCOL_ID)])])),
            A(5, D.sequence([D.uuid(sdp.SDP_PUBLIC_BROWSE_ROOT)])), A(0x100, D.text_string(b'Tastiera')),
            A(0x206, D.sequence([D.sequence([D.unsigned_integer_8(0x22), D.text_string(KEYS + CONS)])]))]}
        h = hid.Device(dev)
        async def manda(n, d): h.send_data(bytes([n]) + d)
    else:
        dev.sdp_service_records = {0x10001: a2dp.make_audio_sink_service_sdp_records(0x10001)}
        S = a2dp.SbcMediaCodecInformation
        caps = avdtp.MediaCodecCapabilities(media_type=avdtp.AVDTP_AUDIO_MEDIA_TYPE, media_codec_type=a2dp.A2DP_SBC_CODEC_TYPE, media_codec_information=S.from_bytes(bytes([0xFF, 0xFF, 2, 53])))
        out = open('/tmp/cuffie.sbc', 'wb', buffering=0); n = [0]
        def server(p):
            print('AVDTP', flush=True)
            sink = p.add_sink(caps)
            def pacco(k):
                n[0] += 1; out.write(k.payload[1:])
                if n[0] % 100 == 1: print('suono', n[0], len(k.payload), flush=True)
            sink.on('rtp_packet', pacco)
            for e in ('configuration', 'open', 'start', 'suspend', 'stop', 'close'): sink.on(e, lambda e=e: print('cuffie:', e, flush=True))
        avdtp.Listener.for_device(dev).on('connection', server)
        async def manda(n, d): pass
    await dev.power_on()
    if le: await dev.start_advertising(auto_restart=True)
    else: await dev.set_discoverable(True); await dev.set_connectable(True)
    print('pronto', dev.public_address, flush=True)
    r = asyncio.StreamReader(); await asyncio.get_running_loop().connect_read_pipe(lambda: asyncio.StreamReaderProtocol(r), sys.stdin)
    while l := (await r.readline()).decode():
        l = l.strip()
        try:
            if l.isdigit(): await linee.put(l)
            elif l == 'muovi':
                for _ in range(10): await manda(2, struct.pack('<4b', 0, 20, 10, 0)); await asyncio.sleep(.02)
            elif l == 'clic': await manda(2, b'\1\0\0\0'); await asyncio.sleep(.05); await manda(2, b'\0\0\0\0')
            elif l.startswith('scrivi '):
                for x in l[7:]:
                    k = 0x2C if x == ' ' else 0x28 if x == '!' else 0x27 if x == '0' else ord(x) - 49 + 0x1E if x.isdigit() else ord(x) - 97 + 4
                    await manda(1, bytes([0, 0, k, 0, 0, 0, 0, 0])); await asyncio.sleep(.03); await manda(1, bytes(8)); await asyncio.sleep(.03)
            elif l == 'staccati': await con['k'].disconnect()
            elif l == 'chiama':
                k = await dev.connect(con['k'].peer_address, transport=BT_BR_EDR_TRANSPORT)
                await k.authenticate(); await k.encrypt()
                if COSA == 'tastiera': await h.connect_control_channel(); await h.connect_interrupt_channel()
            print('fatto', l, flush=True)
        except Exception as e:
            print('errore', repr(e), flush=True)

logging.basicConfig(level=os.environ.get('LOG', 'WARNING'))
asyncio.run(main())
