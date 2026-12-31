#include "inc/mini.h"
@protocol Saluto - (NSString *)saluta:(NSString *)chi; @end
@interface Base : NSObject <Saluto> { int numero; } @property (nonatomic, strong) NSString *nome; @property (nonatomic, weak) id debole; @end
@implementation Base
+ (void)load { printf("load\n"); } + (void)initialize { if (self == [Base class]) printf("initialize\n"); }
- (instancetype)init { if ((self = [super init])) { numero = 7; _nome = @"Città è bella"; } return self; }
- (NSString *)saluta:(NSString *)chi { return [NSString stringWithFormat:@"%@ %@ %d %.2f", _nome, chi, numero, 1.5]; }
- (void)dealloc { printf("fine %s\n", [_nome UTF8String]); } @end
@interface Figlia : Base { NSRect r; } - (NSRect)rett; @end
@implementation Figlia - (instancetype)init { if ((self = [super init])) r = R(1, 2, 3, 4); return self; } - (NSRect)rett { return r; } - (NSString *)saluta:(NSString *)c { return [[super saluta:c] uppercaseString]; } @end
@interface NSString (Mia) - (NSUInteger)doppio; @end
@implementation NSString (Mia) - (NSUInteger)doppio { return [self length] * 2; } @end
static int prova_ecc(int x) { @try { if (x) [NSException raise:@"Mia" format:@"valore %d", x]; return 0; } @catch (NSException *e) { printf("presa: %s\n", [[e reason] UTF8String]); return 1; } @finally { printf("finally\n"); } }
int main(int argc, char **argv) {
    @autoreleasepool {
        Figlia *f = [Figlia new]; Base *g = [Base new]; g.nome = @"G"; f.debole = g; printf("debole %d\n", f.debole != nil); g = nil; printf("debole %d\n", f.debole != nil);
        printf("%s\n", [[f saluta:@"mondo"] UTF8String]); NSRect r = [f rett]; printf("rett %g %g %g %g\n", r.origin.x, r.origin.y, r.size.width, r.size.height);
        printf("doppio %lu protocollo %d\n", [@"abc" doppio], [f conformsToProtocol:@protocol(Saluto)]);
        NSArray *a = @[@"uno", @"due", @"tre"]; __block int tot = 0; [a enumerateObjectsUsingBlock:^(id o, NSUInteger i, BOOL *s) { tot += [o length] * (i + 1); }]; printf("blocco %d\n", tot);
        printf("ecc %d %d\n", prova_ecc(0), prova_ecc(5));
    }
    printf("fatto\n"); return 0;
}
