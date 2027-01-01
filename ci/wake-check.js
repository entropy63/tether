// Fails unless the wake helper can be given to another computer as it is: movable in
// memory (as pe-check.py), only DLLs that every Windows has, no path of this PC, its
// version in its properties, and made for no PC: that would be behind the end of the
// program (see src/trailer.rs).
// Usage: node wake-check.js tether-wake.exe <texts that must not be inside...>
'use strict';
const fs = require('fs'), path = require('path');
const [file, ...texts] = process.argv.slice(2);
const data = fs.readFileSync(file);
const problems = [];
const pe = data.readUInt32LE(0x3c), optional = pe + 24;
const sections = data.readUInt16LE(pe + 6), table = optional + data.readUInt16LE(pe + 20);
if (data.readUInt16LE(optional) !== 0x20b || data.readUInt16LE(pe + 4) !== 0x8664) throw Error('not a 64-bit program');
const at = rva => {
  for (let i = 0; i < sections; i++) {
    const s = table + i * 40, start = data.readUInt32LE(s + 12), raw = data.readUInt32LE(s + 16);
    if (rva >= start && rva < start + raw) return data.readUInt32LE(s + 20) + rva - start;
  }
  throw Error('address outside of the file');
};
const text = from => data.toString('latin1', from, data.indexOf(0, from));
const directory = i => [data.readUInt32LE(optional + 112 + i * 8), data.readUInt32LE(optional + 116 + i * 8)];

const flags = data.readUInt16LE(optional + 70);
if (!(flags & 0x40) || !(flags & 0x20)) problems.push('ASLR is off');
const [relocations, size] = directory(5);
let kinds = 0;
if (!size) problems.push('no relocation table');
else for (let p = at(relocations), end = p + size; p + 8 <= end;) {
  const block = data.readUInt32LE(p + 4);
  if (block < 8) break;
  for (let e = p + 8; e < p + block; e += 2) {
    const kind = data.readUInt16LE(e) >> 12;
    if (kind === 10) kinds++;
    else if (kind) problems.push('a relocation of type ' + kind);
  }
  p += block;
}
if (!kinds) problems.push('no 64-bit relocations');

const dlls = [];
for (let p = at(directory(1)[0]); data.readUInt32LE(p + 12); p += 20) dlls.push(text(at(data.readUInt32LE(p + 12))).toLowerCase());
if (directory(13)[0]) for (let p = at(directory(13)[0]); data.readUInt32LE(p + 4); p += 32) dlls.push(text(at(data.readUInt32LE(p + 4))).toLowerCase());
const known = /^(kernel32|kernelbase|ntdll|user32|advapi32|shell32|ole32|oleaut32|combase|ws2_32|iphlpapi|comctl32|bcryptprimitives|bcrypt|userenv|api-ms-win-(core|crt)-[a-z0-9-]+)\.dll$/;
for (const dll of dlls) if (!known.test(dll) || dll.startsWith('api-ms-win-crt')) problems.push('needs ' + dll);

// Behind the last section there is nothing.
let end = 0;
for (let s = table; s < table + sections * 40; s += 40) end = Math.max(end, data.readUInt32LE(s + 16) + data.readUInt32LE(s + 20));
if (data.length !== end) problems.push(data.length > end ? 'something is behind its end: made for one PC?' : 'it is cut off');

// `load config`: where Windows looks for these DLLs. 0x800 is System32 only.
if (data.readUInt16LE(at(directory(10)[0]) + 78) !== 0x800) problems.push('DLLs are not limited to System32');

// The rest, loaded later, is limited by `main` itself.
if (!data.includes('SetDefaultDllDirectories\0')) problems.push('later DLLs are not limited');

// By this an older one is known when a newer one is installed over it (src/version.rs).
const wanted = /^version = "([\d.]+)"/m.exec(fs.readFileSync(path.join(__dirname, '../crates/tether-wake/Cargo.toml'), 'utf8'))[1];
const record = data.lastIndexOf(Buffer.from('bd04effe00000100', 'hex'));
const version = record < 0 ? 'none' : [10, 8, 14].map(i => data.readUInt16LE(record + i)).join('.');
if (version !== wanted) problems.push(`its version is ${version}, not ${wanted}`);

const lower = data.toString('latin1').toLowerCase(), wide = data.toString('utf16le').toLowerCase(), odd = data.subarray(1).toString('utf16le').toLowerCase();
// A path can be written with either slash.
for (const word of [...texts, ':\\users\\'].flatMap(t => [t.replaceAll('/', '\\'), t.replaceAll('\\', '/')])) {
  const w = word.toLowerCase();
  if (lower.includes(w) || wide.includes(w) || odd.includes(w)) problems.push('holds a text it must not');
}
console.log('Version: ' + version);
console.log('DLLs: ' + [...new Set(dlls)].join(' '));
console.log(problems.length ? 'FAIL ' + problems.join('; ') : 'ok');
process.exit(problems.length ? 1 : 0);
