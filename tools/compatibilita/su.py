# su.py <macchina> <comando linux> [attesa]: esegue il comando da amministratore e torna utente normale, qualunque fosse lo stato
import subprocess, sys
vm, c = sys.argv[1], sys.argv[2]; w = sys.argv[3] if len(sys.argv) > 3 else '8'
def ser(x, t='3'): return subprocess.run(['python3', '/root/lab/ser.py', vm, x, t], capture_output=True, text=True).stdout
def uid(): 
    o = [l.strip() for l in ser('linux id -u').splitlines()]
    return next((l for l in o if l.isdigit()), '?')
if uid() != '0': ser('admin', '2')
print(ser('linux ' + c, w))
if uid() == '0': ser('admin', '2')
print('utente', uid())
