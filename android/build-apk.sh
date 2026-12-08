#!/bin/bash
# Gera o aplicativo Android (AoIP Escuta) sem Gradle: javac + d8 + aapt2 + apksigner.
# Precisa do JDK 17 e do SDK do Android (plataforma 34, build-tools 34.0.0).
# No Mac: tudo em ~/.aoip-android. Em outro lugar (ex.: GitHub Actions) use JAVA_HOME e ANDROID_HOME.
# Chave de assinatura: AOIP_KEYSTORE_B64 (segredo em base64) ou o arquivo AOIP_KEYSTORE
# (padrão ~/.aoip-android/teste.keystore), com AOIP_KS_PASS e AOIP_KS_ALIAS.
# As etapas comuns ficam em apk-sem-gradle.sh (o mesmo arquivo do Reaper Fader).
# Uso: android/build-apk.sh [--so-testes]
set -euo pipefail
cd "$(dirname "$0")"
. ./apk-sem-gradle.sh
VERSION="0.4.1"
VERSION_CODE=8
rm -rf build && mkdir -p build/logic build/test ../dist

echo "== testes da logica (sem Android)"
javac -nowarn -encoding UTF-8 -d build/logic src/org/aoipbridge/listener/{Sap,Rtp,JitterBuffer,Receiver,SeqTracker}.java
javac -nowarn -encoding UTF-8 -cp build/logic -d build/test test/*.java
java -ea -cp build/logic:build/test LogicTest
[ "${1:-}" = "--so-testes" ] && exit 0

echo "== aplicativo"
APK_PLATAFORMA="${APK_PLATAFORMA:-34}" APK_BUILD_TOOLS="${APK_BUILD_TOOLS:-34.0.0}"
apk_ambiente
apk_compilar org/aoipbridge/listener "$VERSION" "$VERSION_CODE"
# Mesma chave sempre (guardada fora do projeto): é o que permite atualizar o app por cima.
APK_KEYSTORE_B64="${AOIP_KEYSTORE_B64:-}"
APK_KEYSTORE="${AOIP_KEYSTORE:-$HOME/.aoip-android/teste.keystore}"
APK_KS_PASS="${AOIP_KS_PASS:-android}" APK_KS_ALIAS="${AOIP_KS_ALIAS:-teste}" APK_KS_NOME="AoIP Escuta"
apk_assinar "../dist/AoIP-Escuta-Android-$VERSION${AOIP_SUFFIX:-}.apk"   # AOIP_SUFFIX=-teste para versao de teste
