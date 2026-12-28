"""Where the threads of a hung bar stood: python -I scripts/test/dump.py [file], by default %APPDATA%/my-taskbar/hang.dmp.
For each thread the place it is at, then what look like return addresses on its stack (some are left over from earlier calls).
Names are the nearest exported function: a guide, not the truth."""
import bisect, os, struct, sys

data = open(sys.argv[1] if len(sys.argv) > 1 else os.path.expandvars(r'%APPDATA%\my-taskbar\hang.dmp'), 'rb').read()
u32 = lambda b, at: struct.unpack_from('<I', b, at)[0]
u64 = lambda b, at: struct.unpack_from('<Q', b, at)[0]
assert data[:4] == b'MDMP', 'not a minidump'
streams = {u32(data, u32(data, 12) + 12 * i): u32(data, u32(data, 12) + 12 * i + 8) for i in range(u32(data, 8))}


class Module:
    def __init__(self, at):
        self.base, self.size, name = u64(data, at), u32(data, at + 8), u32(data, at + 20)
        self.path = data[name + 4:name + 4 + u32(data, name)].decode('utf-16le')
        self.name, self.exports, self.code = os.path.basename(self.path), None, []

    def load(self):
        self.exports = []
        try:
            f = open(self.path, 'rb').read()
            pe = u32(f, 0x3C)
            first = pe + 24 + struct.unpack_from('<H', f, pe + 20)[0]
            sections = [struct.unpack_from('<IIII', f, first + 40 * i + 8) + (u32(f, first + 40 * i + 36),) for i in range(struct.unpack_from('<H', f, pe + 6)[0])]
            self.code = [(va, va + size) for size, va, _, _, flags in sections if flags & 0x20000000]
            raw = lambda rva: next(p + rva - va for size, va, rs, p, _ in sections if va <= rva < va + max(size, rs))
            table = u32(f, pe + 24 + 112)
            if table:
                e = raw(table)
                functions, names, ordinals = (raw(u32(f, e + o)) for o in (28, 32, 36))
                for i in range(u32(f, e + 24)):
                    n = raw(u32(f, names + 4 * i))
                    self.exports.append((u32(f, functions + 4 * struct.unpack_from('<H', f, ordinals + 2 * i)[0]), f[n:f.index(b'\0', n)].decode()))
                self.exports.sort()
        except (OSError, StopIteration, struct.error):
            pass

    def place(self, address):
        if self.exports is None:
            self.load()
        rva = address - self.base
        if self.code and not any(a <= rva < b for a, b in self.code):
            return None
        i = bisect.bisect(self.exports, (rva, '\uffff')) - 1
        near = self.exports[i] if i >= 0 and rva - self.exports[i][0] < 0x2000 else None
        return f'{self.name}!{near[1]}+{rva - near[0]:x}' if near else f'{self.name}+{rva:x}'


at = streams[4]
modules = [Module(at + 4 + 108 * i) for i in range(u32(data, at))]


def place(address):
    m = next((m for m in modules if m.base <= address < m.base + m.size), None)
    return m and m.place(address)


at = streams[3]
for i in range(u32(data, at)):
    t = at + 4 + 48 * i
    context, stack, size, start = u32(data, t + 44), u32(data, t + 36), u32(data, t + 32), u64(data, t + 24)
    rsp, rip = u64(data, context + 0x98), u64(data, context + 0xF8)
    calls = []
    for a in range(max(rsp - start, 0), size - 7, 8):
        p = place(u64(data, stack + a))
        if p and (not calls or calls[-1] != p):
            calls.append(p)
    print(f'thread {u32(data, t)}{"  (main)" if i == 0 else ""}: {place(rip) or hex(rip)}')
    for c in calls[:18 if i == 0 or any('my' in c for c in calls[:40]) else 4]:
        print('   ', c)
