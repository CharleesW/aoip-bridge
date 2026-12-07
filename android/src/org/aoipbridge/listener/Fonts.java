package org.aoipbridge.listener;

import android.content.Context;
import android.graphics.Typeface;

/**
 * Fontes do visual Grafite, embutidas no app (assets/fonts, licenca OFL):
 * Inter para o texto e JetBrains Mono para numeros (dB), iguais as do painel do PC e dos plugins.
 */
final class Fonts {
    static Typeface regular = Typeface.DEFAULT, medium = Typeface.DEFAULT_BOLD, semibold = Typeface.DEFAULT_BOLD, mono = Typeface.MONOSPACE;
    private static boolean loaded;

    static void load(Context ctx) {
        if (loaded) return;
        loaded = true;
        regular = get(ctx, "Inter-Regular.ttf", regular);
        medium = get(ctx, "Inter-Medium.ttf", medium);
        semibold = get(ctx, "Inter-SemiBold.ttf", semibold);
        mono = get(ctx, "JetBrainsMono-Medium.ttf", mono);
    }

    private static Typeface get(Context ctx, String file, Typeface fallback) {
        try { return Typeface.createFromAsset(ctx.getAssets(), "fonts/" + file); } catch (RuntimeException e) { return fallback; }
    }

    private Fonts() {}
}
