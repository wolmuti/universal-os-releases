#include "inc/mini.h"
@interface Cerchio : NSView { int n; } - (void)passo:(id)s; @end
@implementation Cerchio
- (void)drawRect:(NSRect)d { [[NSColor colorWithCalibratedRed:.04 green:.12 blue:.23 alpha:1] set]; NSRectFill([self bounds]); [[NSColor colorWithCalibratedRed:.36 green:.72 blue:1 alpha:1] set]; for (int i = 0; i <= n; i++) [[NSBezierPath bezierPathWithOvalInRect:R(12 + i * 40, 20, 32, 32)] fill]; }
- (void)passo:(id)s { n = (n + 1) % 8; [self setNeedsDisplay:YES]; printf("clic %d\n", n); } @end
@interface Capo : NSObject { NSWindow *w; NSTextField *t, *e; Cerchio *c; } @end
@implementation Capo
- (void)applicationDidFinishLaunching:(id)x {
    w = [[NSWindow alloc] initWithContentRect:R(200, 300, 360, 200) styleMask:15 backing:2 defer:NO]; [w setTitle:@"Programma Mac di prova"];
    t = [[NSTextField alloc] initWithFrame:R(20, 160, 320, 24)]; [t setEditable:NO]; [t setBezeled:NO]; [t setDrawsBackground:NO]; [t setStringValue:@"Ciao da un programma compilato per macOS"]; [[w contentView] addSubview:t];
    e = [[NSTextField alloc] initWithFrame:R(20, 125, 220, 24)]; [[w contentView] addSubview:e];
    c = [[Cerchio alloc] initWithFrame:R(20, 45, 320, 70)]; [[w contentView] addSubview:c];
    NSButton *b = [[NSButton alloc] initWithFrame:R(250, 122, 90, 30)]; [b setTitle:@"Avanti"]; [b setBezelStyle:1]; [b setTarget:c]; [b setAction:@selector(passo:)]; [[w contentView] addSubview:b];
    [w center]; [w makeKeyAndOrderFront:nil]; [NSApp activateIgnoringOtherApps:YES];
    dispatch_async(dispatch_get_global_queue(0, 0), ^{ int s = 0; for (int i = 0; i < 100; i++) s += i; dispatch_async(&_dispatch_main_q, ^{ [e setStringValue:[NSString stringWithFormat:@"dal lavoro: %d", s]]; }); });
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)a { return YES; } @end
int main(void) { @autoreleasepool { [NSApplication sharedApplication]; [NSApp setActivationPolicy:0]; NSMenu *m = [[NSMenu alloc] initWithTitle:@""], *s = [[NSMenu alloc] initWithTitle:@"Prova"]; NSMenuItem *i = [[NSMenuItem alloc] initWithTitle:@"Prova" action:0 keyEquivalent:@""]; [i setSubmenu:s]; [s addItem:[[NSMenuItem alloc] initWithTitle:@"Esci" action:@selector(terminate:) keyEquivalent:@"q"]]; [m addItem:i]; [NSApp setMainMenu:m]; static Capo *k; k = [Capo new]; [NSApp setDelegate:k]; [NSApp run]; } return 0; }
