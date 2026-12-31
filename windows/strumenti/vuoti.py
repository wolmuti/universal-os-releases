#!/usr/bin/env python3
# Scrive src/dw_vuoti.h: per ogni interfaccia di DirectWrite e Direct2D un metodo di riserva per ogni voce,
# con gli argomenti giusti, che risponde "non disponibile". dw.c li usa per tutto cio' che non realizza.
import re,subprocess,os
D=os.path.dirname(os.path.abspath(__file__))+'/../'
src='#define COBJMACROS\n#define CINTERFACE\n#define _WIN32_WINNT 0x0A00\n#include <windows.h>\n#include <d2d1.h>\n#include <dwrite.h>\n'
def pre(cc):return re.sub(r'\s+',' ',subprocess.run([cc,'-E','-P','-x','c','-'],input=src,capture_output=True,text=True,check=True).stdout)
t=pre('i686-w64-mingw32-gcc')
I='''IDWriteFactory IDWriteGdiInterop IDWriteFontFace IDWriteFont IDWriteFontFamily IDWriteFontCollection IDWriteLocalizedStrings IDWriteFontFile IDWriteLocalFontFileLoader IDWriteRenderingParams IDWriteTextFormat IDWriteTextLayout IDWriteInlineObject IDWriteTypography IDWriteTextAnalyzer IDWriteNumberSubstitution IDWriteBitmapRenderTarget IDWriteGlyphRunAnalysis
ID2D1Factory ID2D1DCRenderTarget ID2D1HwndRenderTarget ID2D1BitmapRenderTarget ID2D1SolidColorBrush ID2D1LinearGradientBrush ID2D1RadialGradientBrush ID2D1BitmapBrush ID2D1Bitmap ID2D1GradientStopCollection ID2D1StrokeStyle ID2D1PathGeometry ID2D1RectangleGeometry ID2D1RoundedRectangleGeometry ID2D1EllipseGeometry ID2D1GeometryGroup ID2D1TransformedGeometry ID2D1GeometrySink ID2D1DrawingStateBlock ID2D1Layer'''.split()
out=['// Scritto da strumenti/vuoti.py: non modificare a mano.','static LONG vuoto(const char *n) { static const char *u; if (u != n) { u = n; LOG("[osu] %s: non ancora disponibile", n); } return E_NOTIMPL; }'];fatti={}
def corpo(n):
    m=re.search(r'struct '+n+r'Vtbl \{(.*?)\} ?(?:'+n+r'Vtbl)? ?;',t)
    if not m:raise SystemExit('manca '+n)
    return m[1]
def metodi(n):
    # restituisce [(percorso, tipo, nome, argomenti)]
    r=[]
    for d in corpo(n).split(';'):
        d=re.sub(r'__attribute__ ?\(\((?:__)?\w+(?:__)?\)\)','',d).strip()
        if not d:continue
        b=re.match(r'(\w+)Vtbl (\w+)$',d)
        if b:r+=[(b[2]+'.'+p,rt,nm,a,own) for p,rt,nm,a,own in metodi(b[1])];continue
        m=re.match(r'(.*?)\( ?\*(\w+)\) ?\((.*)\)$',d)
        if not m:raise SystemExit('? '+n+': '+d[:200])
        r.append((m[2],m[1].strip(),m[2],m[3].strip(),n))
    return r
for n in I:
    v=[]
    for p,rt,nm,a,own in metodi(n):
        if nm in('QueryInterface','AddRef','Release'):continue
        f='v_%s_%s'%(own,nm)
        if f not in fatti:
            fatti[f]=1
            if rt=='HRESULT':b='return vuoto("%s.%s");'%(own,nm)
            elif rt=='void':b='vuoto("%s.%s");'%(own,nm)
            else:b='vuoto("%s.%s"); %s z; memset(&z, 0, sizeof z); return z;'%(own,nm,rt)
            out.append('static %s STDMETHODCALLTYPE %s(%s) { %s }'%(rt,f,a,b))
        v.append('.%s = %s'%(p,f))
    out.append('#define VUOTI_%s %s'%(n,', '.join(v)))
open(D+'src/dw_vuoti.h','w').write('\n'.join(out)+'\n')
