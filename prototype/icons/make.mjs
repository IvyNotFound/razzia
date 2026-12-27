// Icône provisoire 32x32 : PNG RGBA emballé dans un ICO.
import zlib from 'zlib';import fs from 'fs';
const n=32,raw=Buffer.alloc((n*4+1)*n);
for(let y=0;y<n;y++)for(let x=0;x<n;x++){const i=y*(n*4+1)+1+x*4,d=Math.hypot(x-15.5,y-15.5);raw.set(d<14?[232,163,61,255]:[0,0,0,0],i)}
const T=[...Array(256)].map((_,k)=>{for(let j=0;j<8;j++)k=k&1?0xedb88320^(k>>>1):k>>>1;return k>>>0});
const crc=b=>{let c=~0>>>0;for(const v of b)c=(T[(c^v)&255]^(c>>>8))>>>0;return(~c)>>>0};
const ch=(t,d)=>{const b=Buffer.concat([Buffer.from(t),d]),l=Buffer.alloc(4),c=Buffer.alloc(4);l.writeUInt32BE(d.length);c.writeUInt32BE(crc(b));return Buffer.concat([l,b,c])};
const h=Buffer.alloc(13);h.writeUInt32BE(n,0);h.writeUInt32BE(n,4);h[8]=8;h[9]=6;
const png=Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),ch('IHDR',h),ch('IDAT',zlib.deflateSync(raw)),ch('IEND',Buffer.alloc(0))]);
const d=Buffer.alloc(22);d.writeUInt16LE(1,2);d.writeUInt16LE(1,4);d[6]=n;d[7]=n;d.writeUInt16LE(1,10);d.writeUInt16LE(32,12);d.writeUInt32LE(png.length,14);d.writeUInt32LE(22,18);
fs.writeFileSync(process.argv[2],Buffer.concat([d,png]));
