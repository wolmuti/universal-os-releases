// Disegna le icone del desktop (tratti SVG 24x24) e scrive kernel/src/icone.bin:
// per ogni icona 24x24 byte di copertura. L'ordine e' quello di `gfx::Icon`.
const { chromium } = require('playwright');
const fs = require('fs');
const icone = [
  'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M3 12h18M12 3c4 5 4 13 0 18M12 3c-4 5-4 13 0 18', // Rete (globo)
  'M6 3h9l4 4v14H6zM9 12h7M9 16h7', // Testo
  'M4 4h16v16H4zM4 10h16M4 15h16M10 4v16', // Tabella
  'M8 5l11 7l-11 7z', // Video
  'M4 5c3-1 6-1 8 1c2-2 5-2 8-1v14c-3-1-6-1-8 1c-2-2-5-2-8-1zM12 6v14', // Libro
  'M3 6h6l2 3h10v10H3z', // Cartella
  'M4 6l6 6l-6 6M12 18h8', // Terminale
  'M7 4h10v16H7zM10 9h4M10 13h4M9 2v3M15 2v3', // Note
  'M4 5h16v11H4zM12 16v3M8 21l4-2l4 2M8 9h5M8 12h8', // Presentazione
  'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z', // Finestre
  'M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.1 2.1M16.3 16.3l2.1 2.1M5.6 18.4l2.1-2.1M16.3 7.7l2.1-2.1', // Ingranaggio
  'M20 12a8 8 0 1 1-2.5-5.8M20 3v5h-5', // Aggiorna
  'M3 12h4l3-8l4 16l3-8h4', // Processi
  'M12 3a9 9 0 1 0 0 18c2 0 2-1.500 1.500-3c-.5-2 1-3 3-3h2c1.500 0 2.500-1.500 2.500-3a9 9 0 0 0-9-9M7.500 12h.01M10 7.500h.01M15 7.500h.01', // Tavolozza
  'M5 3h14v18H5zM8 7h8M8.500 12h.01M12 12h.01M15.500 12h.01M8.500 16.500h.01M12 16.500h.01M15.500 16.500h.01', // Calcolatrice
  'M4 5h16v15H4zM4 10h16M8 3v4M16 3v4M8 14h.01M12 14h.01M16 14h.01', // Calendario
  'M7 9V3h10v6M7 17H4V9h16v8h-3M7 14h10v7H7z', // Stampante
  'M12 3l8 3v6c0 5-4 8-8 9c-4-1-8-4-8-9V6zM8.500 12l2.500 2.500l4.500-5', // Copia di sicurezza
];
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  const out = await p.evaluate((icone) => icone.map((d) => {
    const c = document.createElement('canvas');
    c.width = c.height = 24;
    const g = c.getContext('2d');
    g.lineWidth = 2; g.lineCap = g.lineJoin = 'round';
    g.stroke(new Path2D(d));
    const q = g.getImageData(0, 0, 24, 24).data;
    return Array.from({ length: 576 }, (_, i) => q[i * 4 + 3]);
  }), icone);
  fs.writeFileSync('kernel/src/icone.bin', Buffer.from(out.flat()));
  console.log(icone.length, 'icone');
  await b.close();
})();
