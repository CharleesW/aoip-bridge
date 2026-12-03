// Captura do som do Mac (o que os programas estao tocando) pelo ScreenCaptureKit (macOS 13+).
// E o equivalente do "loopback" do Windows: nao muda a saida de som, so copia. Pede a
// permissao "Gravacao de Tela" (o macOS usa a mesma para som). So audio: a imagem pedida e
// minima e descartada.
#import <Foundation/Foundation.h>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreGraphics/CoreGraphics.h>

typedef void (*aoip_sck_cb)(void *ctx, const float *interleaved, size_t frames, unsigned channels, unsigned rate);

@interface AoIPCaptura : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic) aoip_sck_cb cb;
@property(nonatomic) void *ctx;
@property(nonatomic, strong) SCStream *stream;
@property(atomic) int state; // 0 iniciando, 1 capturando, -1 erro, -2 parou sozinha
@end

static float *g_buf;
static size_t g_cap;

@implementation AoIPCaptura
- (void)stream:(SCStream *)s didOutputSampleBuffer:(CMSampleBufferRef)sb ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !CMSampleBufferIsValid(sb)) return;
    CMFormatDescriptionRef fd = CMSampleBufferGetFormatDescription(sb);
    const AudioStreamBasicDescription *asbd = fd ? CMAudioFormatDescriptionGetStreamBasicDescription(fd) : NULL;
    if (!asbd || asbd->mFormatID != kAudioFormatLinearPCM || !(asbd->mFormatFlags & kAudioFormatFlagIsFloat) || asbd->mBitsPerChannel != 32) return;
    size_t frames = (size_t)CMSampleBufferGetNumSamples(sb);
    unsigned ch = asbd->mChannelsPerFrame ? asbd->mChannelsPerFrame : 1;
    if (frames == 0) return;
    size_t need = 0;
    if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, &need, NULL, 0, NULL, NULL, 0, NULL) != noErr || need == 0) return;
    AudioBufferList *abl = malloc(need);
    CMBlockBufferRef block = NULL;
    if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, NULL, abl, need, NULL, NULL,
            kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &block) == noErr) {
        if (g_cap < frames * ch) {
            free(g_buf);
            g_cap = frames * ch;
            g_buf = malloc(g_cap * sizeof(float));
        }
        BOOL planar = (asbd->mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
        if (planar) {
            for (unsigned c = 0; c < ch && c < abl->mNumberBuffers; c++) {
                const float *src = abl->mBuffers[c].mData;
                size_t n = abl->mBuffers[c].mDataByteSize / sizeof(float);
                for (size_t f = 0; f < frames; f++) g_buf[f * ch + c] = f < n ? src[f] : 0.0f;
            }
        } else if (abl->mNumberBuffers > 0) {
            size_t n = abl->mBuffers[0].mDataByteSize / sizeof(float);
            memcpy(g_buf, abl->mBuffers[0].mData, (n < frames * ch ? n : frames * ch) * sizeof(float));
        }
        self.cb(self.ctx, g_buf, frames, ch, (unsigned)asbd->mSampleRate);
    }
    if (block) CFRelease(block);
    free(abl);
}
- (void)stream:(SCStream *)s didStopWithError:(NSError *)error {
    NSLog(@"captura do som do Mac parou: %@", error);
    self.state = -2;
}
@end

static id g_cap_obj;

// Compilado para macOS 13 com o ScreenCaptureKit "fraco": em sistema mais antigo o programa
// abre normalmente e so a captura diz que nao da.
static BOOL sistema_ok(void) {
    return [[NSProcessInfo processInfo] isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion){13, 0, 0}] && NSClassFromString(@"SCStream") != nil;
}

// 0 = capturando; 1 = falta a permissao "Gravacao de Tela"; 2 = macOS antigo; 3 = outro erro.
int aoip_sck_start(aoip_sck_cb cb, void *ctx) {
    if (sistema_ok()) {
        __block int result = 3;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
            completionHandler:^(SCShareableContent *content, NSError *err) {
            if (err || content.displays.count == 0) {
                NSLog(@"captura do som do Mac: sem permissao ou sem tela: %@", err);
                result = 1;
                dispatch_semaphore_signal(done);
                return;
            }
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:content.displays.firstObject excludingWindows:@[]];
            SCStreamConfiguration *cfg = [SCStreamConfiguration new];
            cfg.capturesAudio = YES;
            cfg.excludesCurrentProcessAudio = YES;
            cfg.sampleRate = 48000;
            cfg.channelCount = 2;
            cfg.width = 2;
            cfg.height = 2;
            cfg.minimumFrameInterval = CMTimeMake(1, 1); // uma imagem por segundo, descartada
            cfg.queueDepth = 3;
            AoIPCaptura *c = [AoIPCaptura new];
            c.cb = cb;
            c.ctx = ctx;
            c.stream = [[SCStream alloc] initWithFilter:filter configuration:cfg delegate:c];
            NSError *e = nil;
            dispatch_queue_t q = dispatch_queue_create("aoip.captura", DISPATCH_QUEUE_SERIAL);
            if (![c.stream addStreamOutput:c type:SCStreamOutputTypeAudio sampleHandlerQueue:q error:&e]) {
                NSLog(@"captura do som do Mac: %@", e);
                dispatch_semaphore_signal(done);
                return;
            }
            [c.stream startCaptureWithCompletionHandler:^(NSError *se) {
                if (se) {
                    NSLog(@"captura do som do Mac nao comecou: %@", se);
                    result = se.code == SCStreamErrorUserDeclined ? 1 : 3;
                } else {
                    c.state = 1;
                    g_cap_obj = c;
                    result = 0;
                }
                dispatch_semaphore_signal(done);
            }];
        }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC)) != 0) return 3;
        return result;
    }
    return 2;
}

// 1 = capturando; 0 = parou (a captura caiu: tentar de novo).
int aoip_sck_alive(void) {
    if (sistema_ok()) {
        AoIPCaptura *c = g_cap_obj;
        return c && c.state == 1;
    }
    return 0;
}

void aoip_sck_stop(void) {
    if (sistema_ok()) {
        AoIPCaptura *c = g_cap_obj;
        g_cap_obj = nil;
        if (c) {
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            [c.stream stopCaptureWithCompletionHandler:^(NSError *e) { dispatch_semaphore_signal(done); }];
            dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
        }
    }
}

// 1 = o macOS ja deu a permissao "Gravacao de Tela" a este programa.
int aoip_sck_permitted(void) {
    return CGPreflightScreenCaptureAccess() ? 1 : 0;
}

// Pede a permissao (o macOS mostra o aviso uma vez; depois, so em Ajustes do Sistema).
void aoip_sck_ask(void) {
    CGRequestScreenCaptureAccess();
}

#ifdef AOIP_SCK_TESTE
// Teste sozinho: clang -DAOIP_SCK_TESTE captura.m ... && ./a.out (toque algo no Mac)
static double g_sum; static size_t g_n; static unsigned g_rate, g_ch;
static void teste_cb(void *ctx, const float *d, size_t frames, unsigned ch, unsigned rate) {
    for (size_t i = 0; i < frames * ch; i++) g_sum += d[i] * d[i];
    g_n += frames * ch; g_rate = rate; g_ch = ch;
}
int main(void) {
    int r = aoip_sck_start(teste_cb, NULL);
    printf("inicio: %d\n", r);
    if (r) return r;
    for (int s = 0; s < 8; s++) { g_sum = 0; g_n = 0; sleep(1); printf("seg %d: %zu amostras, rms %.5f\n", s, g_n, g_n ? sqrt(g_sum / g_n) : 0.0); }
    printf("vivo: %d, %zu amostras, %u canais, %u Hz, nivel rms %.5f\n", aoip_sck_alive(), g_n, g_ch, g_rate, g_n ? sqrt(g_sum / g_n) : 0.0);
    aoip_sck_stop();
    return 0;
}
#endif
