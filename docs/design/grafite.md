# Grafite — visual comum dos apps de áudio

O AoIP (painel do PC e AoIP Escuta no Android) segue o **Grafite**, o mesmo visual dos outros
apps de áudio da família (plugins, RoomAlign, Reaper Fader). A fonte da verdade das cores é
`assets/brand/tokens.json`; o painel (`core/src/ui.html`, `core/src/app.html`) e o Android
(`android/src/org/aoipbridge/listener/Palette.java`) copiam esses valores.

## O que mudou nesta versão

- **Medidores:** verde `#3FC28A` até -6 dB, amarelo claro `#F2C94C` até 0 dB, vermelho `#E5605B`
  acima. Os três têm brilhos bem diferentes, então se distinguem mesmo sem ver cor. No tema
  claro: `#1B7F69`, `#B07D00`, `#B03A3A`.
- **"Funcionando" (`--ok`)** passa a ser o verde da família `#3FC28A`, o mesmo da ação principal.
- **Fontes embutidas:** Inter (Regular, Medium, SemiBold) para texto e JetBrains Mono Medium para
  números. Ficam em `assets/fonts/` (painel, servidas em `/fonts/…`) e `android/assets/fonts/`
  (app). São recortes só com os caracteres latinos (português), licença SIL OFL 1.1 (arquivos
  `*-OFL.txt` ao lado).
- **Ícones de interface:** `assets/brand/icons/` (grade 24, traço 2,2, pontas redondas,
  `currentColor`), no mesmo traço do símbolo.

## Regras

- Fundo e painéis grafite; uma cor de produto por área; texto só em `--text`, `--text-2`, `--text-3`.
- Números que mudam (dB, tempo, IP) em JetBrains Mono ou com `font-variant-numeric: tabular-nums`.
- Nada copiado de outro produto: ícones, cores e medidores são desenhados para a família.
