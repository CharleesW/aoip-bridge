package org.aoipbridge.listener;

/**
 * Numero de sequencia RTP (16 bits): conta perdas e descarta pacotes repetidos ou atrasados.
 * Se chegarem muitos "atrasados" seguidos, quem envia recomecou a contagem (o AoIP do PC
 * reiniciou e voltou a 0): aceita a nova contagem em vez de ficar mudo ate ela alcancar a antiga.
 */
public final class SeqTracker {
    /** Pacotes "atrasados" seguidos que indicam que o envio recomecou (8 ms a 1 ms por pacote). */
    public static final int RESTART_AFTER = 8;
    private int last = -1, rejected;
    public long restarts;

    /** Quantos pacotes se perderam antes deste (0 ou mais), ou -1 para descartar este pacote. */
    public int accept(int seq) {
        seq &= 0xFFFF;
        if (last >= 0) {
            int d = (seq - last) & 0xFFFF;
            if (d == 0 || d > 0x8000) {
                if (++rejected < RESTART_AFTER) return -1;
                restarts++;                     // recomecou: esta e a nova referencia
                d = 1;
            }
            rejected = 0;
            last = seq;
            return d - 1;
        }
        last = seq;
        return 0;
    }
}
