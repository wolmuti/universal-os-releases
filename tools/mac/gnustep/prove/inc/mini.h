// Dichiarazioni minime scritte a mano per le prove: nessuna intestazione di Apple.
#include <stddef.h>
typedef signed char BOOL; typedef long NSInteger; typedef unsigned long NSUInteger; typedef double CGFloat; typedef struct objc_selector *SEL; typedef struct objc_class *Class;
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define nil ((id)0)
typedef struct CGPoint { CGFloat x, y; } NSPoint; typedef struct CGSize { CGFloat width, height; } NSSize; typedef struct CGRect { NSPoint origin; NSSize size; } NSRect;
static inline NSRect R(CGFloat x, CGFloat y, CGFloat w, CGFloat h) { NSRect r = {{x,y},{w,h}}; return r; }
int printf(const char *, ...); int strcmp(const char *, const char *);
@class NSString, NSArray, NSColor, NSFont, NSMenu, NSEvent;
@protocol NSObject - (BOOL)isKindOfClass:(Class)c; - (NSString *)description; - (BOOL)respondsToSelector:(SEL)s; - (BOOL)conformsToProtocol:(id)p; @end
__attribute__((objc_root_class)) @interface NSObject <NSObject> { Class isa; } + (instancetype)alloc; + (instancetype)new; - (instancetype)init; + (Class)class; - (void)dealloc; - (void)performSelector:(SEL)s withObject:(id)o afterDelay:(double)d; @end
@interface NSString : NSObject + (instancetype)stringWithFormat:(NSString *)f, ...; - (NSUInteger)length; - (const char *)UTF8String; - (NSString *)uppercaseString; - (NSInteger)integerValue; @end
@interface NSConstantString : NSString @end
@interface NSArray : NSObject - (NSUInteger)count; + (instancetype)arrayWithObjects:(const id *)o count:(NSUInteger)n; - (id)objectAtIndex:(NSUInteger)i; - (void)enumerateObjectsUsingBlock:(void (^)(id, NSUInteger, BOOL *))b; @end
@interface NSException : NSObject + (void)raise:(NSString *)n format:(NSString *)f, ...; - (NSString *)reason; @end
@interface NSResponder : NSObject @end
@interface NSView : NSResponder - (instancetype)initWithFrame:(NSRect)r; - (void)addSubview:(NSView *)v; - (NSRect)bounds; - (void)setNeedsDisplay:(BOOL)b; - (void)setAutoresizingMask:(NSUInteger)m; @end
@interface NSControl : NSView - (void)setTarget:(id)t; - (void)setAction:(SEL)a; - (NSString *)stringValue; - (void)setStringValue:(NSString *)s; - (void)setFont:(NSFont *)f; @end
@interface NSTextField : NSControl - (void)setEditable:(BOOL)b; - (void)setBezeled:(BOOL)b; - (void)setDrawsBackground:(BOOL)b; @end
@interface NSButton : NSControl - (void)setTitle:(NSString *)s; - (void)setBezelStyle:(NSUInteger)s; @end
@interface NSWindow : NSResponder - (instancetype)initWithContentRect:(NSRect)r styleMask:(NSUInteger)m backing:(NSUInteger)b defer:(BOOL)d; - (void)setTitle:(NSString *)s; - (NSView *)contentView; - (void)makeKeyAndOrderFront:(id)s; - (void)center; - (void)setDelegate:(id)d; - (void)close; @end
@interface NSColor : NSObject + (NSColor *)colorWithCalibratedRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a; + (NSColor *)whiteColor; - (void)set; @end
@interface NSBezierPath : NSObject + (NSBezierPath *)bezierPathWithOvalInRect:(NSRect)r; - (void)fill; @end
@interface NSFont : NSObject + (NSFont *)systemFontOfSize:(CGFloat)s; @end
@interface NSMenuItem : NSObject - (instancetype)initWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k; - (void)setSubmenu:(NSMenu *)m; @end
@interface NSMenu : NSObject - (instancetype)initWithTitle:(NSString *)t; - (void)addItem:(NSMenuItem *)i; @end
@interface NSApplication : NSResponder + (NSApplication *)sharedApplication; - (void)run; - (void)setDelegate:(id)d; - (void)setMainMenu:(NSMenu *)m; - (void)terminate:(id)s; - (BOOL)setActivationPolicy:(NSInteger)p; - (void)activateIgnoringOtherApps:(BOOL)b; @end
extern NSApplication *NSApp; void NSRectFill(NSRect r);
typedef struct dispatch_queue_s *dispatch_queue_t; extern struct dispatch_queue_s _dispatch_main_q; dispatch_queue_t dispatch_get_global_queue(long, unsigned long); void dispatch_async(dispatch_queue_t, void (^)(void));
