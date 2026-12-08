# Funções comuns para gerar um APK Android sem Gradle: aapt2 + javac + d8 + zipalign + apksigner.
# Usado pelo AoIP Escuta (aoip-bridge/android) e pelo Reaper Fader (live-audio-tools/ReaperFader).
# As duas cópias (android/apk-sem-gradle.sh e shared/android/apk-sem-gradle.sh) devem ficar iguais.
#
# Uso, dentro do build-apk.sh de cada app (depois de "cd" para a pasta do app):
#   . caminho/apk-sem-gradle.sh
#   apk_ambiente                      # acha JDK e SDK; define BT (build-tools) e PLAT (android.jar)
#   apk_compilar <pacote> <versao> <versionCode>      # gera build/aligned.apk
#   apk_assinar <saida.apk>           # assina e confere
#
# Variáveis que o app (ou quem chama) pode definir:
#   ANDROID_HOME / ANDROID_SDK_ROOT   SDK do Android (padrão: ~/.aoip-android/sdk)
#   JAVA_HOME                         JDK 17+ (padrão no Mac: ~/.aoip-android/jdk-17*/Contents/Home)
#   APK_PLATAFORMA                    ex.: 34 (padrão: a mais nova instalada)
#   APK_BUILD_TOOLS                   ex.: 34.0.0 (padrão: a mais nova instalada)
#   APK_KEYSTORE                      arquivo da chave de assinatura
#   APK_KEYSTORE_B64                  a chave em base64 (segredo do GitHub); se existir, vence APK_KEYSTORE
#   APK_KS_PASS / APK_KS_ALIAS        senha e apelido da chave (padrão: android / teste)
#   APK_KS_NOME                       nome usado se for preciso gerar uma chave nova
# A chave nunca fica no repositório: vem do segredo, de um arquivo local, ou é gerada (e avisa).

APK_MIN_SDK="${APK_MIN_SDK:-23}"
APK_TARGET_SDK="${APK_TARGET_SDK:-34}"

apk_ambiente() {
    local T="$HOME/.aoip-android"
    if [ -z "${JAVA_HOME:-}" ] && ls -d "$T"/jdk-17*/Contents/Home >/dev/null 2>&1; then
        export JAVA_HOME="$(ls -d "$T"/jdk-17*/Contents/Home | head -1)"
    fi
    [ -n "${JAVA_HOME:-}" ] && PATH="$JAVA_HOME/bin:$PATH"
    SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$T/sdk}}"
    if [ -n "${APK_BUILD_TOOLS:-}" ]; then BT="$SDK/build-tools/$APK_BUILD_TOOLS"
    else BT="$(ls -d "$SDK"/build-tools/* 2>/dev/null | sort -V | tail -1 || true)"; fi
    if [ -n "${APK_PLATAFORMA:-}" ]; then PLAT="$SDK/platforms/android-$APK_PLATAFORMA/android.jar"
    else PLAT="$(ls -d "$SDK"/platforms/android-* 2>/dev/null | sort -V | tail -1 || true)/android.jar"; fi
    if [ ! -x "$BT/aapt2" ] || [ ! -f "$PLAT" ]; then
        echo "!! SDK do Android incompleto em '$SDK' (precisa de platforms/android-34+ e build-tools 34+)." >&2
        echo "   Defina ANDROID_HOME (e, se quiser, APK_PLATAFORMA / APK_BUILD_TOOLS)." >&2
        return 1
    fi
    echo "== SDK: build-tools $(basename "$BT"), $(basename "$(dirname "$PLAT")")"
}

# apk_compilar org/exemplo/app 1.2.3 45 -> build/aligned.apk (pastas: src/, res/, assets/, AndroidManifest.xml)
apk_compilar() {
    local PKG="$1" VER="$2" CODE="$3"
    rm -rf build/classes build/dex build/gen && mkdir -p build/classes build/dex build/gen
    "$BT/aapt2" compile --dir res -o build/res.zip
    "$BT/aapt2" link -o build/base.apk --manifest AndroidManifest.xml -I "$PLAT" -A assets build/res.zip --java build/gen \
        --min-sdk-version "$APK_MIN_SDK" --target-sdk-version "$APK_TARGET_SDK" --version-code "$CODE" --version-name "$VER"
    javac -nowarn -encoding UTF-8 --release 8 -cp "$PLAT" -d build/classes src/"$PKG"/*.java build/gen/"$PKG"/R.java \
        > build/javac.log 2>&1 || { cat build/javac.log; return 1; }
    grep -v "bootstrap class path\|warning\|^Note:" build/javac.log || true
    "$BT/d8" --release --lib "$PLAT" --min-api "$APK_MIN_SDK" --output build/dex $(find build/classes -name '*.class')
    (cd build/dex && zip -q -j ../base.apk classes.dex)
    "$BT/zipalign" -f 4 build/base.apk build/aligned.apk
}

# apk_assinar ../dist/App-1.2.3.apk
apk_assinar() {
    local OUT="$1"
    local KS="${APK_KEYSTORE:-build/assinatura.keystore}"
    export APK_KS_PASS="${APK_KS_PASS:-android}"
    local ALIAS="${APK_KS_ALIAS:-teste}"
    if [ -n "${APK_KEYSTORE_B64:-}" ]; then
        KS="build/assinatura.keystore"
        printf '%s' "$APK_KEYSTORE_B64" | base64 -d > "$KS"
        echo "== assinatura: chave do segredo (base64)"
    elif [ -f "$KS" ]; then
        echo "== assinatura: $KS"
    else
        echo "!! Chave '$KS' não existe: gerando uma nova. Um APK com chave diferente NÃO instala por cima do atual." >&2
        [ -n "${GITHUB_ACTIONS:-}" ] && echo "::warning::APK assinado com chave provisória (falta o segredo da chave)."
        mkdir -p "$(dirname "$KS")"
        keytool -genkeypair -keystore "$KS" -storepass "$APK_KS_PASS" -keypass "$APK_KS_PASS" -alias "$ALIAS" \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=${APK_KS_NOME:-App} teste" > /dev/null 2>&1
    fi
    mkdir -p "$(dirname "$OUT")"
    "$BT/apksigner" sign --ks "$KS" --ks-key-alias "$ALIAS" --ks-pass env:APK_KS_PASS --key-pass env:APK_KS_PASS \
        --out "$OUT" build/aligned.apk
    "$BT/apksigner" verify "$OUT"
    [ "$KS" = "build/assinatura.keystore" ] && [ -n "${APK_KEYSTORE_B64:-}" ] && rm -f "$KS"
    echo "pronto: dist/$(basename "$OUT")"
}
