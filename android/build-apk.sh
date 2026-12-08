#!/bin/bash
# Gera o aplicativo Android (AoIP Escuta) sem Gradle: javac + d8 + aapt2 + apksigner.
# Precisa do JDK 17 e do SDK do Android (plataforma 34, build-tools 34.0.0).
# No Mac: tudo em ~/.aoip-android. Em outro lugar (ex.: GitHub Actions) use as variaveis
# JAVA_HOME e ANDROID_HOME. Chave de assinatura: AOIP_KEYSTORE (+ AOIP_KS_PASS, AOIP_KS_ALIAS).
set -euo pipefail
cd "$(dirname "$0")"
T="$HOME/.aoip-android"
if [ -d "$T" ] && ls -d "$T"/jdk-17*/Contents/Home >/dev/null 2>&1; then
    export JAVA_HOME="$(ls -d "$T"/jdk-17*/Contents/Home | head -1)"
fi
[ -n "${JAVA_HOME:-}" ] && PATH="$JAVA_HOME/bin:$PATH"
if [ -d "$T/sdk" ]; then SDK="$T/sdk"; else SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"; fi
BT="$SDK/build-tools/34.0.0"
PLAT="$SDK/platforms/android-34/android.jar"
VERSION="0.4.0"
VERSION_CODE=7
rm -rf build && mkdir -p build/logic build/test build/classes build/dex build/gen ../dist

echo "== testes da logica (sem Android)"
javac -nowarn -encoding UTF-8 -d build/logic src/org/aoipbridge/listener/{Sap,Rtp,JitterBuffer,Receiver}.java
javac -nowarn -encoding UTF-8 -cp build/logic -d build/test test/*.java
java -ea -cp build/logic:build/test LogicTest
[ "${1:-}" = "--so-testes" ] && exit 0

echo "== aplicativo"
# Recursos (icone, tema claro/escuro) e fontes em assets/: compila, liga ao manifesto e gera o R.java.
"$BT/aapt2" compile --dir res -o build/res.zip
"$BT/aapt2" link -o build/base.apk --manifest AndroidManifest.xml -I "$PLAT" -A assets build/res.zip --java build/gen \
    --min-sdk-version 23 --target-sdk-version 34 --version-code "$VERSION_CODE" --version-name "$VERSION"
javac -nowarn -encoding UTF-8 -source 8 -target 8 -cp "$PLAT" -d build/classes src/org/aoipbridge/listener/*.java build/gen/org/aoipbridge/listener/R.java > build/javac.log 2>&1 \
    || { cat build/javac.log; exit 1; }
grep -v "bootstrap class path\|^1 warning\|system modules" build/javac.log || true
"$BT/d8" --release --lib "$PLAT" --min-api 23 --output build/dex $(find build/classes -name '*.class')
(cd build/dex && zip -q -j ../base.apk classes.dex)
"$BT/zipalign" -f 4 build/base.apk build/aligned.apk
# Chave de assinatura de teste, guardada fora do projeto: a mesma chave permite atualizar o app.
KS="${AOIP_KEYSTORE:-$T/teste.keystore}"
export KS_PASS="${AOIP_KS_PASS:-android}"
KS_ALIAS="${AOIP_KS_ALIAS:-teste}"
if [ ! -f "$KS" ]; then
    mkdir -p "$(dirname "$KS")"
    keytool -genkeypair -keystore "$KS" -storepass "$KS_PASS" -keypass "$KS_PASS" -alias "$KS_ALIAS" \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=AoIP Escuta teste" >/dev/null 2>&1
fi
OUT="../dist/AoIP-Escuta-Android-$VERSION${AOIP_SUFFIX:-}.apk"   # AOIP_SUFFIX=-teste para versao de teste
"$BT/apksigner" sign --ks "$KS" --ks-key-alias "$KS_ALIAS" --ks-pass env:KS_PASS --key-pass env:KS_PASS --out "$OUT" build/aligned.apk
"$BT/apksigner" verify "$OUT" && echo "pronto: dist/$(basename "$OUT")"
