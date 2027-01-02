// Disegna le faccine del pannello delle emoji (Win e punto) con il carattere Noto Color Emoji (licenza OFL 1.1)
// e scrive kernel/src/emoji.bin: numero (16 bit), poi per ognuna la lunghezza del testo, il testo UTF-8 e
// 28x28 punti RGBA; tutto compresso con deflate.
const { chromium } = require('playwright');
const fs = require('fs');
const zlib = require('zlib');
const elenco = '😀 😃 😄 😁 😆 😅 😂 🤣 😊 😇 🙂 🙃 😉 😌 😍 🥰 😘 😗 😋 😛 😜 🤪 🤨 🧐 🤓 😎 🥳 😏 😒 😞 😔 😟 😕 🙁 😣 😖 😫 😩 🥺 😢 😭 😤 😠 😡 🤯 😳 🥵 🥶 😱 😨 😰 😥 🤗 🤔 🤭 🤫 😶 😐 😑 😬 🙄 😯 😮 😲 🥱 😴 🤤 😵 🤐 🤢 🤮 🤧 😷 🤒 🤕 🤑 🤠 😈 👻 💀 👽 🤖 🎃 😺 😸 😹 😻 🙈 🙉 🙊 👍 👎 👌 ✌️ 🤞 🤟 🤘 👈 👉 👆 👇 ✋ 👋 🤝 👏 🙌 🙏 💪 👀 ❤️ 🧡 💛 💚 💙 💜 🖤 🤍 💔 💕 💖 💯 ✨ ⭐ 🌟 🔥 💧 ☀️ 🌙 ⛅ 🌧️ ❄️ 🌈 🎉 🎁 🎂 🍕 🍔 🍝 🍎 ☕ 🍷 🍺 ⚽ 🏆 🎵 🎬 📷 💻 📱 ✉️ 📎 📌 ✏️ 📅 ⏰ 💡 🔒 🔑 ✅ ❌ ❓ ❗ ⚠️ ➡️ ⬅️ ⬆️ ⬇️ 🏠 🚗 ✈️ 🚀 🌍 🐶 🐱 🌹 🌻 🍀'.split(' ');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  const out = await p.evaluate(async (elenco) => {
    await document.fonts.load('24px "Noto Color Emoji"');
    return elenco.map((e) => {
      const c = document.createElement('canvas');
      c.width = c.height = 28;
      const g = c.getContext('2d');
      g.font = '23px "Noto Color Emoji"'; g.textAlign = 'center'; g.textBaseline = 'middle';
      g.fillText(e, 14, 15);
      return Array.from(g.getImageData(0, 0, 28, 28).data);
    });
  }, elenco);
  const parti = [Buffer.from([elenco.length & 255, elenco.length >> 8])];
  let vuote = 0;
  elenco.forEach((e, i) => {
    const t = Buffer.from(e, 'utf8');
    if (!out[i].some((v, k) => k % 4 === 3 && v > 0)) vuote++;
    parti.push(Buffer.from([t.length]), t, Buffer.from(out[i]));
  });
  fs.writeFileSync('kernel/src/emoji.bin', zlib.deflateRawSync(Buffer.concat(parti), { level: 9 }));
  console.log(elenco.length, 'emoji,', vuote, 'vuote,', fs.statSync('kernel/src/emoji.bin').size, 'byte');
  await b.close();
})();
