package org.aoipbridge.listener;

/**
 * Cores da identidade visual, as mesmas do painel do PC e dos plugins Live Audio Tools
 * (LiveAudioTools/shared/LATLookAndFeel.h): fundo grafite e uma cor so do produto.
 * O app usa sempre o escuro, como os plugins; o claro ficou para quem precisar.
 */
final class Palette {
    final boolean dark;
    final int bg, surface, field, border, borderInput, text, text2, text3;
    final int action, onAction, ok, info, warn, err, okBg, infoBg, warnBg, errBg, neutralBg;
    final int route, meterTrack, well, line;
    // medidor em tres zonas, como o Reaper Fader e os plugins (aceso e apagado)
    static final int M_G = 0xFF2FD158, M_Y = 0xFFFFD60A, M_R = 0xFFFF3B30, M_G_OFF = 0xFF0E2A10, M_Y_OFF = 0xFF2E2B0B, M_R_OFF = 0xFF3B0F0F;
    static final int BRAND = 0xFF26A88B; // verde do no central do simbolo, igual nos dois temas

    private Palette(boolean dark) {
        this.dark = dark;
        if (dark) {
            bg = 0xFF121417; surface = 0xFF1A1D22; field = 0xFF22262C; border = 0xFF2C3138; borderInput = 0xFF2C3138;
            text = 0xFFE6E8EB; text2 = 0xFF8B929B; text3 = 0xFF7C848E;
            action = 0xFF3FC28A; onAction = 0xFF0D0F12;
            ok = 0xFF2FD158; info = 0xFF4EA4F5; warn = 0xFFE8A33D; err = 0xFFE5605B;
            okBg = 0x1A2FD158; infoBg = 0x1F4EA4F5; warnBg = 0x1FE8A33D; errBg = 0x1FE5605B; neutralBg = 0xFF22262C;
            route = 0xFF3FC28A; meterTrack = 0xFF0D0F12; well = 0xFF0F1114; line = 0xFF2C3138;
        } else {
            bg = 0xFFF4F6F8; surface = 0xFFFFFFFF; field = 0xFFFFFFFF; border = 0xFFD5DBE2; borderInput = 0xFF7F8A97;
            text = 0xFF171B21; text2 = 0xFF4A5564; text3 = 0xFF5F6B79;
            action = 0xFF1B7F69; onAction = 0xFFFFFFFF;
            ok = 0xFF1B7455; info = 0xFF2B66AD; warn = 0xFF8A5A10; err = 0xFFB03A3A;
            okBg = 0xFFE3F3ED; infoBg = 0xFFE4EEFA; warnBg = 0xFFFBF0DC; errBg = 0xFFFBE6E6; neutralBg = 0xFFEEF1F4;
            route = 0xFF1B7F69; meterTrack = 0xFFE3E8ED; well = 0xFFEEF1F4; line = 0xFFD5DBE2;
        }
    }

    static Palette of(boolean dark) { return new Palette(dark); }

    /** Cor do texto/icone de um estado: "ok", "bad", "warn", "info" ou "" (neutro). */
    int fg(String kind) {
        switch (kind) {
            case "ok": return ok;
            case "bad": return err;
            case "warn": return warn;
            case "info": return info;
            default: return text2;
        }
    }

    int bgOf(String kind) {
        switch (kind) {
            case "ok": return okBg;
            case "bad": return errBg;
            case "warn": return warnBg;
            case "info": return infoBg;
            default: return neutralBg;
        }
    }
}
