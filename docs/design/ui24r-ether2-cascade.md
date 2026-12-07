# Ui24R: porta ETHERNET 2 (cascade) → AES67

Estudo feito em 2026-11-20 sobre o firmware **3.5.8328** (`uiupdate-k-3.5.8328-ui24v3`), por
engenharia reversa do pacote de atualização (imagens ext4 extraídas, `umixsrv` desmontado em
Thumb-2). Nada foi alterado na mesa.

## O que é a ETHERNET 2

| Fato | De onde veio |
|---|---|
| A ETHERNET 2 serve **só** ao modo *Cascade*: barramento de áudio **32 x 32, nos dois sentidos**, entre duas Ui24R, com cabo direto (sem switch). | Base de conhecimento da Harman; no binário: `casc.0.src` … `casc.31.src` (32 fontes de saída) |
| O Linux da mesa **não vê** essa porta. Só existe `eth0` (ETHERNET 1), `wlan0`, `wlan1`. | `/etc/systemd/network/` do `100-system.img`; `umixsrv` só cita `eth0` |
| A porta é ligada ao **FPGA** (Gowin `ui24_Gowin.bin` na revisão v3; Altera `fw.jam`/`fw_scu.jam` nas antigas). O FPGA gera e lê os quadros. | Strings `Start GoWin FPGA`, `Set FPGA to Master/Slave` |
| O PHY é um **Atheros AR8035** (ou DM9119NX, conforme a revisão), configurado pelo `umixsrv` via MDIO. | Strings `Start to initiate the PHY AR8035` / `DM9119NX` |
| O AR8035 tem o anúncio de gigabit **desligado** (reg. 9 `&= ~0x0300`), EEE desligado (MMD3 0x805D, MMD7 0x3C = 0) e há um caminho que força o reg. 0 = `0x2100` → **100 Mbit/s full-duplex**. | Função em `0x7b9a0`–`0x7bcf8` do `umixsrv` |
| Uma mesa é *Master* e a outra *Slave*: o FPGA da Slave segue o relógio da Master. | `settings.cascade.master`, `Set FPGA to Slave` |
| O controle (fader, mute, snapshot, mute groups, VCA) é sincronizado **pela rede normal**, não pela ETHERNET 2: a Slave abre `GET /raw` no IP da outra mesa (`settings.cascade.remote`) e troca mensagens `SETD^`, `SETS^`, `ALIVE` (o mesmo protocolo dos apps). | `MixerModule_SlaveConnector`, `mixer_slaveconn` |
| Opções: `settings.cascade.enabled`, `.master`, `.remote`, `.snapsync`, `.mgsync`, `.vcasync`, `.ch24solo`; estado `var.cascade.connected`. | strings |

Conta de banda: 32 canais x 48 kHz x 24 bits = 36,9 Mbit/s por sentido (49 Mbit/s em 32 bits).
Cabe em 100 Mbit/s, o que bate com o PHY limitado a 100.

## O que ainda não se sabe (e só a captura responde)

O formato dos quadros sai do FPGA; o bitstream não dá para ler. Falta descobrir:

1. Se são quadros Ethernet "normais" (preâmbulo, SFD, CRC válido) — uma placa de rede comum
   recebe. Se o CRC for inválido ou não houver, só placas com `rx-all` (Intel e1000e/igb/igc,
   Realtek r8169 em Linux) entregam.
2. EtherType, endereços, cabeçalho, quantas amostras por quadro, 24 ou 32 bits, ordem dos canais.
3. Se a Master só transmite quando vê a Slave (link, quadros de volta ou `var.cascade.connected`
   pela rede de controle).

## Passo 1 — capturar

Material: um computador **Linux** com uma placa de rede livre (mini PC com Intel i210/i225/i226
é o ideal; Raspberry Pi 4/5 também serve) e um cabo direto até a ETHERNET 2 da Ui24R.

1. Na mesa: Settings → Cascade → ligar, modo **Master**.
2. No Linux (placa sem IP, fora do NetworkManager):

       sudo python3 tools/ether2-sniff.py eth1 --segundos 10 --pcap cascade-silencio.pcap

3. Repetir com um tom de 1 kHz roteado em `casc.0` (Cascade Out 1) e silêncio no resto, depois o
   tom em `casc.1`. Comparando os .pcap fica claro onde cada canal está no quadro.
4. Se não aparecer nada: testar o modo **Slave** na mesa (talvez a Slave transmita a volta logo
   de cara) e conferir com `ethtool eth1` se o link subiu em 100/Full.

### Sem Linux: Mac ou Windows

O mais provável é o FPGA usar quadros Ethernet com CRC válido (é o jeito comum de usar um PHY);
nesse caso Mac e Windows recebem normalmente. Só se a captura vier vazia com o link aceso é que
precisa de Linux, e aí basta um pendrive com Ubuntu "live" no notebook (sem instalar nada).

Antes de ligar o cabo, deixe a placa **sem IP**, para o computador não mandar lixo (DHCP, mDNS)
para o FPGA da mesa.

**Windows (notebook, porta de cabo; a igreja fica no Wi-Fi):**
1. Instale o Wireshark (vem com o Npcap).
2. Propriedades do adaptador Ethernet: desmarque IPv4 e IPv6.
3. Cabo da ETHERNET 2 até o notebook. No Gerenciador de Dispositivos, se o link não subir,
   ajuste "Velocidade e Duplex" para 100 Mbps Full Duplex.
4. Wireshark → interface Ethernet → capturar 10 s → Arquivo → Salvar como `.pcapng`.
   Pela linha de comando: `"C:\Program Files\Wireshark\dumpcap.exe" -i Ethernet -a duration:10 -w cascade.pcapng`

**Mac (precisa de adaptador USB/Thunderbolt-Ethernet; este Mac não tem porta de cabo):**
1. Ajustes do Sistema → Rede → adaptador → TCP/IP: Configurar IPv4 "Desligado", IPv6 "Somente link-local" ou desligado.
2. `networksetup -listallhardwareports` para achar o nome (ex.: `en7`).
3. `sudo tcpdump -i en7 -s 0 -w cascade.pcap` (Ctrl+C depois de 10 s).
   Se o link não subir: `sudo ifconfig en7 media 100baseTX mediaopt full-duplex`.

**Analisar (em qualquer sistema):**

    python3 tools/ether2-sniff.py --ler cascade.pcapng
    python3 tools/ether2-sniff.py --ler silencio.pcapng --comparar tom-out1.pcapng

A comparação mostra em que byte começa o canal com o tom e de quanto em quanto ele se repete
(testado com capturas sintéticas: acha "32 canais de 24 bits, canal no byte 18").

## Passo 2 — o conversor (duas portas)

```
 Ui24R ETHERNET 2 ──cabo── [porta A: quadros crus do cascade]
                              │  conversor Linux (aoip-bridge)
 Rede AES67 / Dante ─────── [porta B: RTP L24 + PTPv2 + SAP]
```

- **Ui24R → rede:** ler os quadros na porta A (AF_PACKET), tirar as 32 amostras de cada instante
  e entregar ao `aoip-core` como se fosse uma placa de som de 32 canais. O núcleo já faz fila com
  correção de relógio e conversão de taxa, que é exatamente o que falta aqui: a mesa tem relógio
  próprio, a rede AES67 segue o PTP.
- **Rede → Ui24R (volta, 32 canais):** a mesa fica em Master; o conversor faz papel de Slave e
  manda um quadro de volta para cada quadro recebido. Assim o ritmo de envio segue o relógio da
  mesa sem deriva; o áudio que vem da rede passa pela mesma conversão de taxa ao contrário.
- **Controle:** se a mesa exigir a Slave "conectada", o conversor responde na rede normal como
  uma Ui24R (descoberta em UDP 8088, `helloui-v1`, e o `/raw` com `ALIVE`). Só fazer isso se a
  captura mostrar que é necessário.
- Para o PTP ficar bom, a porta B deve ter carimbo de tempo em hardware (Intel i210/i225/i226).

Uma Ui24R real nunca deve ser ligada ao conversor e a outra Ui24R ao mesmo tempo: o cascade é
ponto a ponto.

## Arquivos

- `tools/ether2-sniff.py` — análise de capturas .pcap/.pcapng (qualquer sistema) e captura
  direta no Linux. Sem dependências.
- O firmware desmontado ficou numa pasta temporária; para refazer: extrair as imagens ext4 do
  pacote `uiupdate-*.zip`, `strings` e `llvm-objdump --triple=thumbv7-linux-gnueabihf` no
  `200-mixer/mixer/umixsrv`.
