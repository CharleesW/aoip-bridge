#!/usr/bin/env python3
"""telnet-ui — cliente telnet mínimo para a Ui24R (o macOS não tem mais o `telnet`).

    python3 telnet-ui.py <IP-da-mesa>

* Você digita normalmente (login, senha, comandos). Ctrl+] encerra.
* Tudo o que a MESA mostra vai também para ~/Desktop/cascade/telnet-ui.log.
  O que você digita NÃO é gravado (a senha não fica em lugar nenhum; o eco do
  login vem da própria mesa, e na senha ela não ecoa).
* Linhas escritas no arquivo ~/Desktop/cascade/telnet-ui.cmd são enviadas para a
  sessão (assim outra janela/programa pode mandar comandos de diagnóstico).
"""
import os, select, socket, sys, termios, tty

if len(sys.argv) < 2:
    sys.exit('uso: python3 telnet-ui.py <IP-da-mesa>')
host = sys.argv[1]
d = os.path.expanduser('~/Desktop/cascade'); os.makedirs(d, exist_ok=True)
logf = open(os.path.join(d, 'telnet-ui.log'), 'ab', buffering=0)
cmdp = os.path.join(d, 'telnet-ui.cmd')
open(cmdp, 'w').close(); cmd_pos = 0

IAC, DONT, DO, WONT, WILL, SB, SE = 255, 254, 253, 252, 251, 250, 240
ECHO, SGA = 1, 3

s = socket.create_connection((host, 23), timeout=5); s.setblocking(False)
old = termios.tcgetattr(sys.stdin)
tty.setraw(sys.stdin.fileno())

def negotiate(data):
    out = bytearray(); reply = bytearray(); i = 0
    while i < len(data):
        b = data[i]
        if b == IAC and i + 1 < len(data):
            c = data[i + 1]
            if c in (DO, DONT, WILL, WONT) and i + 2 < len(data):
                o = data[i + 2]
                if c == WILL:   reply += bytes([IAC, DO if o in (ECHO, SGA) else DONT, o])
                elif c == DO:   reply += bytes([IAC, WILL if o == SGA else WONT, o])
                i += 3; continue
            if c == SB:
                j = data.find(bytes([IAC, SE]), i)
                i = j + 2 if j >= 0 else len(data); continue
            if c == IAC: out.append(IAC); i += 2; continue
            i += 2; continue
        out.append(b); i += 1
    if reply: s.sendall(bytes(reply))
    return bytes(out)

try:
    while True:
        r, _, _ = select.select([s, sys.stdin], [], [], 0.3)
        if s in r:
            data = s.recv(65536)
            if not data: break
            text = negotiate(data)
            os.write(sys.stdout.fileno(), text); logf.write(text)
        if sys.stdin in r:
            k = os.read(sys.stdin.fileno(), 1024)
            if b'\x1d' in k: break
            s.sendall(k.replace(b'\n', b'\r'))
        try:
            with open(cmdp, 'rb') as f:
                f.seek(cmd_pos); extra = f.read()
            if extra:
                cmd_pos += len(extra); s.sendall(extra.replace(b'\n', b'\r\n'))
        except OSError:
            pass
finally:
    termios.tcsetattr(sys.stdin, termios.TCSADRAIN, old)
    print('\r\n[telnet encerrado]')
