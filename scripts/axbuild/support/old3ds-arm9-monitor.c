/* Independent board observer, not an ARM9 kernel. No allocation or SD access. */
#include <stdint.h>

#define WORDS 231u
#define SHARED ((volatile uint32_t *)0x23ef1000u)
#define MAILBOX ((volatile uint32_t *)0x23ef0000u)
#define TICKS_PER_SECOND (67027964u / 1024u)

struct watch { uint32_t beat, sequence, changed, irq_at_change; int started; };

/* Pure decision logic also compiled into the host boundary check. */
int monitor_watch(struct watch *w, uint32_t now, uint32_t beat,
                  uint32_t sequence, uint32_t irq, uint32_t buttons) {
    if ((buttons & 12u) == 12u || (buttons & 0x308u) == 0x308u) return 1;
    if (beat != w->beat || (!w->started && sequence != w->sequence)) {
        w->beat = beat; w->sequence = sequence; w->changed = now;
        w->irq_at_change = irq;
        if (beat) w->started = 1;
    }
    uint32_t limit = (w->started ? 20u : 60u) * TICKS_PER_SECOND;
    return (uint32_t)(now - w->changed) >= limit ? (w->started ? 2 : 3) : 0;
}

static int valid_bottom(uint32_t address) {
    return !(address & 3u) && address >= 0x18000000u && address <= 0x18600000u - 320u * 240u * 3u;
}

/* The native driver can replace both Luma buffers with a new page.
 * Follow only aligned, fully in-VRAM RGB888 frames, even after capture. */
static int adopt_scanout(uint32_t slots[2], uint32_t address) {
    if (!valid_bottom(address) || (address & 4095u) ||
        (slots[0]==address && slots[1]==address)) return 0;
    slots[0]=slots[1]=address;
    return 1;
}

#ifndef MONITOR_HOST_CHECK
static uint32_t frozen[WORDS];
static uint32_t bottom[2];
static uint32_t partial;
static void drain(void) {
    uint32_t zero = 0;
    __asm__ volatile("mcr p15,0,%0,c7,c10,4" :: "r"(zero) : "memory");
}
static uint16_t timer_read(unsigned word) {
    return ((volatile uint16_t *)0x10003000u)[word];
}
static void timer_write(unsigned word, uint16_t value) {
    ((volatile uint16_t *)0x10003000u)[word] = value;
}
static uint32_t now(void) {
    uint16_t hi, lo, again;
    /* A failed hardware timer must not trap manual capture in a retry loop. */
    for (unsigned attempt=0;attempt<4;++attempt) {
        hi=timer_read(2);lo=timer_read(0);again=timer_read(2);
        if (hi==again) break;
    }
    return ((uint32_t)hi << 16) | lo;
}
static uint32_t keys(void) {
    return ~(uint32_t)*(volatile uint16_t *)0x10146000u & 0xfffu;
}
/* Five columns per glyph, least-significant bit at the top. */
static const uint8_t font[36][5] = {
 {0x3e,0x51,0x49,0x45,0x3e},{0,0x42,0x7f,0x40,0},{0x42,0x61,0x51,0x49,0x46},
 {0x21,0x41,0x45,0x4b,0x31},{0x18,0x14,0x12,0x7f,0x10},{0x27,0x45,0x45,0x45,0x39},
 {0x3c,0x4a,0x49,0x49,0x30},{1,0x71,9,5,3},{0x36,0x49,0x49,0x49,0x36},
 {6,0x49,0x49,0x29,0x1e},
 {0x7e,0x11,0x11,0x11,0x7e},{0x7f,0x49,0x49,0x49,0x36},
 {0x3e,0x41,0x41,0x41,0x22},{0x7f,0x41,0x41,0x22,0x1c},
 {0x7f,0x49,0x49,0x49,0x41},{0x7f,9,9,9,1},
 {0x3e,0x41,0x49,0x49,0x7a},{0x7f,8,8,8,0x7f},
 {0,0x41,0x7f,0x41,0},{0x20,0x40,0x41,0x3f,1},
 {0x7f,8,0x14,0x22,0x41},{0x7f,0x40,0x40,0x40,0x40},
 {0x7f,2,0x0c,2,0x7f},{0x7f,4,8,0x10,0x7f},
 {0x3e,0x41,0x41,0x41,0x3e},{0x7f,9,9,9,6},
 {0x3e,0x41,0x51,0x21,0x5e},{0x7f,9,0x19,0x29,0x46},
 {0x46,0x49,0x49,0x49,0x31},{1,1,0x7f,1,1},
 {0x3f,0x40,0x40,0x40,0x3f},{0x1f,0x20,0x40,0x20,0x1f},
 {0x3f,0x40,0x38,0x40,0x3f},{0x63,0x14,8,0x14,0x63},
 {7,8,0x70,8,7},{0x61,0x51,0x49,0x45,0x43}
};
static uint8_t column(char c, unsigned x) {
    if (c >= '0' && c <= '9') return font[(unsigned)(c-'0')][x];
    if (c >= 'A' && c <= 'Z') return font[10u+(unsigned)(c-'A')][x];
    if (c == ':') return x == 2 ? 0x24 : 0;
    if (c == '-') return 8;
    if (c == '=') return 0x14;
    if (c == '/') return (uint8_t)(0x40u >> x);
    return 0;
}
static void pixel(unsigned x, unsigned y) {
    if (x >= 320 || y >= 240) return;
    uint32_t offset = (x * 240u + 239u - y) * 3u;
    for (unsigned b = 0; b < 2; ++b) {
        if (b && bottom[1] == bottom[0]) continue;
        volatile uint8_t *out = (volatile uint8_t *)(bottom[b] + offset);
        out[0] = 255; out[1] = 255; out[2] = 255;
    }
}
static void text(unsigned row, unsigned col, const char *s) {
    while (*s && col < 26) {
        for (unsigned x=0;x<5;++x) {
            uint8_t bits=column(*s,x);
            for (unsigned y=0;y<7;++y) if (bits & (1u<<y)) {
                pixel(col*12+x*2,row*16+y*2); pixel(col*12+x*2+1,row*16+y*2);
                pixel(col*12+x*2,row*16+y*2+1); pixel(col*12+x*2+1,row*16+y*2+1);
            }
        }
        ++s; ++col;
    }
}
static void hex(unsigned row, unsigned col, uint32_t value) {
    char s[9];
    for (unsigned i=0;i<8;++i) s[i]="0123456789ABCDEF"[(value>>(28-i*4))&15];
    s[8]=0; text(row,col,s);
}
static void field(unsigned row, const char *name, uint32_t value) {
    text(row,0,name); hex(row,9,value);
}
static void pair(unsigned row, const char *name, uint32_t hi, uint32_t lo) {
    text(row,0,name); hex(row,5,hi); text(row,13,":"); hex(row,14,lo);
}
static void clear_bottom(void) {
    for (unsigned b=0;b<2;++b) {
        if (b && bottom[1]==bottom[0]) continue;
        volatile uint32_t *out=(volatile uint32_t *)bottom[b];
        for (unsigned i=0;i<320u*240u*3u/4u;++i) out[i]=0;
    }
}
static void live_boot(void) {
    clear_bottom();
    text(0,0,"ARM9 V54 LIVE / HEX");
    field(2,"POLLS",SHARED[22]); field(3,"A9 TICKS",SHARED[23]);
    field(4,"KEYS",SHARED[24]); field(5,"STAGE",SHARED[5]);
    field(6,"BEAT",SHARED[6]); field(7,"IRQ",SHARED[7]);
    field(8,"SWITCH",SHARED[8]); field(9,"SEQ",SHARED[4]);
    field(10,"BOTTOM",bottom[0]);
    text(11,0,"START SELECT SNAPSHOT");
    text(12,0,"OR L R START");
    text(14,0,"PHOTO IF STUCK");
    drain(); SHARED[27]++;
}
/* Sample independently of ARM11 progress. Eleven two-second intervals
 * span the watchdog window. Each row is approximate, not a transaction. */
struct sample { uint32_t stamp, beat, timer, switches; };
static struct sample history[16];
static unsigned cursor, count;
static void observe(uint32_t stamp) {
    if (count && stamp-history[(cursor+15)&15].stamp < 2*TICKS_PER_SECOND) return;
    history[cursor]=(struct sample){stamp,SHARED[6],SHARED[7],SHARED[8]};
    cursor=(cursor+1)&15;
    if (count<12) ++count;
}
static void draw(unsigned page, unsigned reason, int irq_live) {
    clear_bottom();
    text(0,0,"ARM9 V54 FROZEN LOG");
    if (page == 0) {
        text(1,0,reason==1 ? "MANUAL CAPTURE" : reason==2 ? "HEARTBEAT STALL" : "EARLY BOOT STALL");
        text(2,0,partial ? "PARTIAL" : "STAGE");hex(2,9,frozen[5]);hex(2,18,frozen[6]);
        field(3,"TMR / SW",frozen[7]);hex(3,18,frozen[8]);
        pair(4,"PREV",frozen[10],frozen[9]); pair(5,"NEXT",frozen[12],frozen[11]);
        pair(6,"IRQ",frozen[14],frozen[13]);
        field(7,"STEP / N",frozen[60]);hex(7,18,frozen[224]);
        field(8,"SP OUT IN",frozen[225]);hex(8,18,frozen[228]);
        field(9,"TO SP LR",frozen[226]);hex(9,18,frozen[227]);
        field(10,"PANIC LN",frozen[229]);hex(10,18,frozen[230]);
        field(11,"PSR / A9",frozen[15]);hex(11,18,frozen[23]);
        text(12,0,reason==1 ? "A11 NOT FORCED TO HALT" : irq_live ? "TMR MOVED SINCE LAST BEAT" : "TMR SAME AS LAST BEAT");
        text(13,0,"A9"); hex(13,4,SHARED[22]); text(13,13,"BEAT"); hex(13,18,SHARED[29]);
        text(14,0,"TMR"); hex(14,4,SHARED[30]); text(14,13,"SW"); hex(14,18,SHARED[31]);
    } else if (page==1) {
        static const char *const labels[]={
            "GEN","IRQ SEQ","OP","LOAD","COUNT","CTRL","STATUS","SOURCE"
        };
        text(1,0,"1 TIMER  PROGRAM  RETURN");
        for (unsigned i=0;i<8;i++) {
            text(i+2,0,labels[i]);
            hex(i+2,9,frozen[36+i]);
            hex(i+2,18,frozen[44+i]);
        }
        text(10,0,"WFI      ENTER    LEAVE");
        text(11,0,"COUNT");hex(11,9,frozen[52]);hex(11,18,frozen[54]);
        text(12,0,"IRQ SEQ");hex(12,9,frozen[53]);hex(12,18,frozen[55]);
        field(13,"IRQ LINE",frozen[32]);hex(13,18,frozen[59]);
        field(14,"TRAP PC",frozen[57]);hex(14,18,frozen[56]);
    } else if (page==2) {
        text(1,0,"2 IRQ HISTORY NEWEST FIRST");
        text(2,0,"PC       SP       FLAGS");
        for (unsigned i=0;i<8 && i<frozen[32];++i) {
            uint32_t seq=frozen[32]-i, slot=192+(seq&7)*4;
            if (frozen[slot]!=seq) { text(3+i,0,"INCOMPLETE"); continue; }
            hex(3+i,0,frozen[slot+1]); hex(3+i,9,frozen[slot+2]); hex(3+i,18,frozen[slot+3]);
        }
        field(11,"IRQ SEQ",frozen[32]);
        field(12,"LIVE PC",SHARED[33]);
        field(13,"REASON",frozen[21]);
        hex(11,18,frozen[60]); /* scheduler phase */
        hex(12,18,frozen[61]); /* frames entered */
        hex(13,18,frozen[62]); /* frames released */
        field(14,"REPEAT",frozen[63]);hex(14,18,SHARED[63]);
    } else if (page==3) {
        text(1,0,"3 EVERY 2S NEWEST FIRST");
        text(2,0,"BEAT     TIMER    SWITCH");
        for (unsigned i=0;i<count;++i) {
            struct sample h=history[(cursor+15-i)&15];
            hex(i+3,0,h.beat); hex(i+3,9,h.timer); hex(i+3,18,h.switches);
        }
    } else {
        field(1,"PAGE",page);
        for (unsigned item=0;item<4;++item) {
            unsigned back=(page-4)*4+item, row=2+item*3;
            uint32_t seq=frozen[4]-back;
            unsigned slot=64+(seq&31)*4;
            if (frozen[4]<=back || frozen[slot]!=seq) { text(row,0,"EMPTY OR INCOMPLETE"); continue; }
            text(row,0,"SEQ");hex(row,4,seq);text(row+1,0,"TAG");hex(row+1,4,frozen[slot+1]);
            text(row+2,0,"A");hex(row+2,2,frozen[slot+2]);text(row+2,12,"B");hex(row+2,14,frozen[slot+3]);
        }
        text(14,0,"LEFT/RIGHT  PHOTO NOW");
    }
    drain(); SHARED[27]++;
}
static void capture(void) {
    SHARED[2]=1;drain();partial=1;
    for (unsigned attempt=0;attempt<3;++attempt) {
        uint32_t before=SHARED[20];
        for (unsigned i=0;i<WORDS;++i) frozen[i]=SHARED[i];
        drain();
        if (!(before&1) && before==SHARED[20]) { partial=0;break; }
    }
}
void boot_monitor_arm9_init(void) {
    uint32_t control;
    __asm__ volatile("mrc p15,0,%0,c1,c0,0" : "=r"(control));
    /* Never clear unknown dirty firmware caches to make the monitor appear live. */
    SHARED[19]=control;
    if (control&5u) { SHARED[0]=0xbad00001u;drain();return; }
    bottom[0]=MAILBOX[3];bottom[1]=MAILBOX[6];
    if (!valid_bottom(bottom[0])) { SHARED[0]=0xbad00002u;drain();return; }
    if (!valid_bottom(bottom[1])) bottom[1]=bottom[0];
    for (unsigned i=0;i<WORDS;++i) SHARED[i]=0;
    SHARED[19]=control;SHARED[1]=1;
    timer_write(1,0);timer_write(3,0);timer_write(0,0);timer_write(2,0);
    timer_write(3,0x84);timer_write(1,0x83);
    drain();SHARED[0]=0x31474d42u;drain();
}
/* I2C2, MCU write address 0x4a. Power register 0x20 uses bit 0
 * for power-off and bit 2 for normal reset. No unbounded bus waits. */
static int bus_idle(volatile uint8_t *bus) {
    for (unsigned n=0;n<1000000;++n)
        if (!(bus[1]&0x80)) return 1;
    return 0;
}
static int mcu_byte(volatile uint8_t *bus, uint8_t data, uint8_t control) {
    bus[0]=data;
    bus[1]=control;
    return bus_idle(bus) && (bus[1]&0x10);
}
static void request_power(uint8_t command) {
    volatile uint8_t *bus=(volatile uint8_t *)0x10144000u;
    for (unsigned n=0;n<3;n++) {
        if (!bus_idle(bus)) return;
        if (mcu_byte(bus,0x4a,0xc2) && mcu_byte(bus,0x20,0xc0) &&
            mcu_byte(bus,command,0xc1)) return;
        if (!bus_idle(bus)) return;
        bus[1]=0xc5;
    }
}
void boot_monitor_arm9_run(void) {
    if (SHARED[0]!=0x31474d42u) for (;;) __asm__ volatile("nop");
    SHARED[26]=0x50575231u;drain();
    struct watch watch={0,0,now(),0,0};
    uint32_t live_stamp=0, live_poll=0;
    int boot_display=1;
    unsigned reason=0,page=0;int irq_live=0;
    uint32_t previous_keys=0, redraw=0, polls=0;
    for (;;) {
        uint32_t stamp=now(),buttons=keys();
        uint32_t power=SHARED[25];
        if (power==0x52535431u || power==0x4f464631u) {
            SHARED[25]=0;drain();
            request_power(power==0x52535431u ? 4 : 1);
        }
        SHARED[22]=++polls;SHARED[23]=stamp;SHARED[24]=buttons;
        /* Stop normal drawing permanently before userspace owns the keyboard.
         * A frozen display is deliberately independent of the ARM11 console. */
        int moved=adopt_scanout(bottom,SHARED[28]);
        if (SHARED[5]>=101u) boot_display=0;
        if (!reason && boot_display && (moved || !live_poll ||
            (uint32_t)(stamp-live_stamp)>=TICKS_PER_SECOND/2 ||
            (uint32_t)(polls-live_poll)>=64u)) {
            live_boot(); live_stamp=stamp; live_poll=polls;
        }
        if (!reason) {
            observe(stamp);
            reason=(unsigned)monitor_watch(&watch,stamp,SHARED[6],SHARED[4],SHARED[7],buttons);
            if (reason) { irq_live=SHARED[7]!=watch.irq_at_change;capture();draw(0,reason,irq_live);redraw=stamp; }
        } else {
            unsigned old=page;
            unsigned entries=frozen[4]>32 ? 32 : frozen[4];
            unsigned last=3+(entries+3)/4;
            if ((buttons&0x10) && !(previous_keys&0x10)) page=page==last ? 0 : page+1;
            if ((buttons&0x20) && !(previous_keys&0x20)) page=page==0 ? last : page-1;
            if (moved || page!=old || (uint32_t)(stamp-redraw)>TICKS_PER_SECOND ||
                (uint32_t)(polls-frozen[22])%128u==0) {
                draw(page,reason,irq_live);redraw=stamp;
            }
        }
        previous_keys=buttons;
        /* Keep polling keys even if the timer clock is gated or stops. */
        for (unsigned budget=0;budget<4096 &&
             (uint32_t)(now()-stamp)<TICKS_PER_SECOND/100u;++budget) {
            for (unsigned pause=0;pause<1000;++pause) __asm__ volatile("nop");
        }
    }
}
#else
#include <assert.h>
int main(void) {
    uint32_t slots[2]={0x18123400,0x18167000};
    assert(!adopt_scanout(slots,0));
    assert(!adopt_scanout(slots,0x18000004));
    assert(!adopt_scanout(slots,0x185ff000));
    assert(slots[0]==0x18123400 && slots[1]==0x18167000);
    assert(adopt_scanout(slots,0x18200000));
    assert(slots[0]==0x18200000 && slots[1]==0x18200000);
    assert(!adopt_scanout(slots,0x18200000));
    struct watch w={0,0,0,0,0};
    assert(!monitor_watch(&w,100,0,1,0,0));
    assert(!monitor_watch(&w,200,1,1,2,0));
    assert(!monitor_watch(&w,200+19*TICKS_PER_SECOND,1,1,50,0));
    assert(monitor_watch(&w,200+20*TICKS_PER_SECOND,1,1,60,0)==2);
    assert(!monitor_watch(&w,300+20*TICKS_PER_SECOND,2,2,61,0));
    assert(monitor_watch(&w,301+20*TICKS_PER_SECOND,2,2,61,12)==1);
    assert(monitor_watch(&w,301+20*TICKS_PER_SECOND,2,2,61,0x308)==1);
    struct watch early={0,0,0,0,0};
    assert(monitor_watch(&early,60*TICKS_PER_SECOND,0,0,0,0)==3);
    struct watch progress={0,0,0,0,0};
    assert(!monitor_watch(&progress,59*TICKS_PER_SECOND,0,1,0,0));
    assert(!monitor_watch(&progress,61*TICKS_PER_SECOND,0,1,0,0));
    assert(monitor_watch(&progress,119*TICKS_PER_SECOND,0,1,0,0)==3);
    assert(!monitor_watch(&w,302+20*TICKS_PER_SECOND,3,3,62,1));
    struct watch wrap={1,1,0xfffffff0u,0,1};
    assert(!monitor_watch(&wrap,100,1,1,0,0));
    assert(monitor_watch(&wrap,20*TICKS_PER_SECOND,1,1,0,0)==2);
    return 0;
}
#endif
