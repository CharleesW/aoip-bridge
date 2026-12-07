#!/usr/bin/env python3
"""ether2-sniff — estuda o tráfego da porta ETHERNET 2 (cascade) da Soundcraft Ui24R.

Dois jeitos de usar:

1) Ler uma captura feita no Mac (tcpdump) ou no Windows (Wireshark), em qualquer sistema:

       python3 ether2-sniff.py --ler cascade.pcap

2) Capturar direto num Linux (placa dedicada, sem IP), como root:

       sudo python3 ether2-sniff.py eth1 --segundos 10 --pcap cascade.pcap

A análise conta os quadros por EtherType, tamanho e endereço, mede quadros/s e Mbit/s,
mostra o começo de cada tipo de quadro e procura disposições de 32 canais em 24/32 bits.
Com --comparar outra.pcap mostra quais bytes mudam entre duas capturas (ex.: silêncio x tom
no Cascade Out 1), o que revela onde fica cada canal.

Sem dependências: só Python 3. Entende .pcap clássico e .pcapng (o padrão do Wireshark).
"""
import argparse, collections, os, struct, subprocess, sys, time


# ---------- leitura de arquivos ----------

def read_pcap(path):
    data = open(path, 'rb').read()
    magic = data[:4]
    if magic in (b'\xd4\xc3\xb2\xa1', b'\xa1\xb2\xc3\xd4', b'\x4d\x3c\xb2\xa1', b'\xa1\xb2\x3c\x4d'):
        le = magic in (b'\xd4\xc3\xb2\xa1', b'\x4d\x3c\xb2\xa1')
        nano = magic in (b'\x4d\x3c\xb2\xa1', b'\xa1\xb2\x3c\x4d')
        e = '<' if le else '>'
        link = struct.unpack_from(e + 'I', data, 20)[0]
        if link != 1:
            sys.exit('captura não é Ethernet (linktype %d)' % link)
        pos = 24
        while pos + 16 <= len(data):
            s, us, incl, _ = struct.unpack_from(e + 'IIII', data, pos)
            pos += 16
            yield s + us / (1e9 if nano else 1e6), data[pos:pos + incl]
            pos += incl
    elif magic == b'\x0a\x0d\x0d\x0a':
        pos = 0; e = '<'; tsres = {}
        while pos + 12 <= len(data):
            bt = struct.unpack_from(e + 'I', data, pos)[0]
            if bt == 0x0A0D0D0A:
                e = '<' if data[pos + 8:pos + 12] == b'\x4d\x3c\x2b\x1a' else '>'
                bt = 0x0A0D0D0A
            blen = struct.unpack_from(e + 'I', data, pos + 4)[0]
            if blen < 12:
                break
            body = data[pos + 8:pos + blen - 4]
            if bt == 1:  # interface description
                link = struct.unpack_from(e + 'H', body, 0)[0]
                res = 1e6
                op = 8
                while op + 4 <= len(body):
                    code, ln = struct.unpack_from(e + 'HH', body, op)
                    if code == 0:
                        break
                    if code == 9:
                        v = body[op + 4]
                        res = 2 ** (v & 0x7f) if v & 0x80 else 10 ** v
                    op += 4 + ((ln + 3) & ~3)
                tsres[len(tsres)] = (link, res)
            elif bt == 6:  # enhanced packet
                iface, hi, lo, incl, _ = struct.unpack_from(e + 'IIIII', body, 0)
                link, res = tsres.get(iface, (1, 1e6))
                if link == 1:
                    yield ((hi << 32) | lo) / res, body[20:20 + incl]
            elif bt == 3:  # simple packet
                yield 0.0, body[4:]
            pos += blen
    else:
        sys.exit('formato de arquivo desconhecido (use .pcap ou .pcapng)')


# ---------- captura no Linux ----------

def capture_linux(dev, seconds, out):
    import socket
    if os.geteuid() != 0:
        sys.exit('rode com sudo')
    subprocess.run(['ip', 'link', 'set', dev, 'up', 'promisc', 'on'], check=False)
    for args in (['-K', dev, 'rx-all', 'on'], ['-K', dev, 'rx-fcs', 'on'],
                 ['--set-eee', dev, 'eee', 'off']):
        try:
            subprocess.run(['ethtool', *args], check=False, capture_output=True)
        except FileNotFoundError:
            pass
    s = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3))
    s.bind((dev, 0)); s.settimeout(0.5)
    frames = []
    t0 = time.time()
    with open(out, 'wb') as f:
        f.write(struct.pack('<IHHiIII', 0xa1b2c3d4, 2, 4, 0, 0, 65535, 1))
        while time.time() - t0 < seconds:
            try:
                d, addr = s.recvfrom(65535)
            except socket.timeout:
                continue
            if addr[2] == socket.PACKET_OUTGOING:
                continue
            t = time.time(); sec = int(t)
            f.write(struct.pack('<IIII', sec, int((t - sec) * 1e6), len(d), len(d)) + d)
            frames.append((t, d))
    print('Captura gravada em', os.path.abspath(out))
    return frames


# ---------- análise ----------

NOISE = {0x0800: 'IPv4', 0x86dd: 'IPv6', 0x0806: 'ARP', 0x88cc: 'LLDP', 0x88f7: 'PTP'}


def hexline(b, n=64):
    return ' '.join('%02x' % x for x in b[:n])


def analyse(frames):
    if not frames:
        print('Nenhum quadro. Veja: o link subiu (100 Mbit/s full)? O cascade está ligado'
              ' (Master)? Talvez a placa descarte quadros fora do padrão: tente Linux.')
        return
    dur = max(frames[-1][0] - frames[0][0], 1e-9)
    nbytes = sum(len(d) for _, d in frames)
    print('\n%d quadros em %.2f s  =  %.0f quadros/s,  %.2f Mbit/s'
          % (len(frames), dur, len(frames) / dur, nbytes * 8 / dur / 1e6))
    kinds = collections.Counter(); sizes = collections.Counter(); first = {}
    srcs = collections.Counter(); dsts = collections.Counter()
    for _, d in frames:
        et = struct.unpack_from('!H', d, 12)[0] if len(d) >= 14 else -1
        kinds[et] += 1; sizes[(et, len(d))] += 1
        dsts[d[0:6].hex(':')] += 1; srcs[d[6:12].hex(':')] += 1
        first.setdefault((et, len(d)), d[:96])
    print('\nEtherType:')
    for et, c in kinds.most_common():
        print('  0x%04x  %-5s %8d' % (et, NOISE.get(et, ''), c))
    print('\nOrigem (MAC): ', srcs.most_common(4))
    print('Destino (MAC):', dsts.most_common(4))
    print('\nTipos (EtherType, tamanho) e começo do quadro:')
    for (et, ln), c in sizes.most_common(12):
        print('  0x%04x  %5d bytes  x%d  %s' % (et, ln, c, NOISE.get(et, '')))
        print('     ', hexline(first[(et, ln)]))
        if et in NOISE:
            continue
        for bps in (3, 4):
            for crc in (0, 4):
                p = ln - 14 - crc
                for hdr in range(0, 33):
                    if p - hdr > 0 and (p - hdr) % (32 * bps) == 0:
                        print('      possível: cabeçalho %d B + %d amostras x 32 canais x %d bits%s'
                              % (hdr, (p - hdr) // (32 * bps), bps * 8, ' (+CRC)' if crc else ''))
                        break
    main = [(t, d) for t, d in frames if len(d) >= 14
            and struct.unpack_from('!H', d, 12)[0] not in NOISE]
    gaps = sorted(b[0] - a[0] for a, b in zip(main, main[1:]) if b[0] > a[0])
    if gaps:
        med = gaps[len(gaps) // 2]
        print('\nIntervalo mediano entre quadros de áudio: %.1f us (%.0f Hz)  ->  48000 / %.2f'
              % (med * 1e6, 1 / med, 48000 * med))
    # bytes que nunca mudam = cabeçalho; bytes que contam = número de sequência
    if len(main) > 10:
        common = collections.Counter(len(d) for _, d in main).most_common(1)[0][0]
        same = [d for _, d in main if len(d) == common][:2000]
        fixed = [i for i in range(common) if all(d[i] == same[0][i] for d in same)]
        print('\nQuadros de %d bytes: %d bytes fixos (provável cabeçalho): %s'
              % (common, len(fixed), compress(fixed)))
        for i in range(min(common, 40)):
            seq = [d[i] for d in same[:50]]
            diffs = {(b - a) & 0xff for a, b in zip(seq, seq[1:])}
            if len(diffs) == 1 and diffs != {0}:
                print('  byte %d sobe %d a cada quadro: contador/sequência' % (i, diffs.pop()))
    return main


def compress(idx):
    out = []; start = prev = None
    for i in idx:
        if start is None:
            start = prev = i
        elif i == prev + 1:
            prev = i
        else:
            out.append('%d-%d' % (start, prev) if prev != start else str(start)); start = prev = i
    if start is not None:
        out.append('%d-%d' % (start, prev) if prev != start else str(start))
    return ', '.join(out[:30]) + (' ...' if len(out) > 30 else '')


def compare(a, b):
    """Quais posições variam muito numa captura e pouco na outra (ex.: tom x silêncio)."""
    def energy(frames):
        frames = [d for _, d in frames]
        if not frames:
            return {}, 0
        ln = collections.Counter(len(d) for d in frames).most_common(1)[0][0]
        fr = [d for d in frames if len(d) == ln][:3000]
        var = []
        for i in range(ln):
            vals = [d[i] for d in fr]
            m = sum(vals) / len(vals)
            var.append(sum((v - m) ** 2 for v in vals) / len(vals))
        return var, ln
    va, la = energy(a); vb, lb = energy(b)
    if la != lb:
        print('\nAs capturas têm quadros de tamanhos diferentes (%d x %d).' % (la, lb))
        return
    hot = [i for i in range(la) if va[i] > 4 * (vb[i] + 1) or vb[i] > 4 * (va[i] + 1)]
    print('\nPosições que mudam entre as capturas (%d): %s' % (len(hot), compress(hot)))
    starts = [i for i in hot if i - 1 not in hot]
    if len(starts) > 1:
        steps = collections.Counter(b - a for a, b in zip(starts, starts[1:]))
        step, _ = steps.most_common(1)[0]
        width = len(hot) // len(starts)
        print('  %d blocos de %d bytes, um a cada %d bytes: amostra de %d bits, %d bytes por instante'
              ' (= %d canais de %d bits?)' % (len(starts), width, step, width * 8, step,
                                              step // width if width else 0, width * 8))
        print('  o canal com o tom começa no byte %d do quadro' % starts[0])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('dev', nargs='?', help='Linux: placa ligada na ETHERNET 2 (ex.: eth1)')
    ap.add_argument('--ler', help='analisar um .pcap/.pcapng feito no Mac ou Windows')
    ap.add_argument('--comparar', help='segunda captura para comparar com a primeira')
    ap.add_argument('--segundos', type=float, default=10)
    ap.add_argument('--pcap', default='cascade.pcap')
    a = ap.parse_args()
    if a.ler:
        frames = list(read_pcap(a.ler))
    elif a.dev:
        frames = capture_linux(a.dev, a.segundos, a.pcap)
    else:
        ap.error('informe --ler ARQUIVO ou a placa (Linux)')
    main_frames = analyse(frames)
    if a.comparar:
        print('\n===== segunda captura:', a.comparar)
        other = analyse(list(read_pcap(a.comparar)))
        compare(main_frames or [], other or [])


if __name__ == '__main__':
    main()
