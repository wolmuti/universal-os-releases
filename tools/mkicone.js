// Disegna le icone del desktop (tratti SVG 24x24) e scrive kernel/src/icone.bin e icone40.bin:
// per ogni icona 24x24 (o 40x40) byte di copertura. L'ordine e' quello di `gfx::Icon`.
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
  'M9 3h6v6H9zM12 9v5M5 14h14M5 14v4M19 14v4M3 20h4M17 20h4', // Rete via cavo
  'M3 9.500a13 13 0 0 1 18 0M6 13a8.500 8.500 0 0 1 12 0M9 16.500a4.200 4.200 0 0 1 6 0M12 20h.01', // Wi-Fi
  'M7 7.500l10 9l-5 4.500v-18l5 4.500l-10 9', // Bluetooth
  'M4 9.500v5h3.500l5 4v-13l-5 4zM16 9a4 4 0 0 1 0 6M18.500 6.500a8 8 0 0 1 0 11', // Suono
  'M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14M10 11v6M14 11v6', // Cestino
  'M4 5h16v14H4zM4 14h16M16 16.500h.01', // Disco
  'M12 4a4 4 0 1 0 0 8a4 4 0 1 0 0-8M4.500 20c1-4 4-5.500 7.500-5.500s6.500 1.500 7.500 5.500', // Persona
  'M10.500 4a6.500 6.500 0 1 0 0 13a6.500 6.500 0 1 0 0-13M15.500 15.500l5 5', // Cerca
  'M7 7l10 10M17 7l-10 10', // Chiudi
  'M7 11h10v9H7zM9 11V7.500a3 3 0 0 1 6 0V11', // Lucchetto
  'M5 8h14l-1 12H6zM9 10V7a3 3 0 0 1 6 0v3', // Borsa dello Store
  'M8.5 11l7-4M8.5 13l7 4M6 9.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5zM18 3.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5zM18 15.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5z', // Condivisioni
  'M4 14h16v6H4zM5 13.500L18 4.500M8 17h.01M12 17h4', // Scanner
  'M3 8h15v8H3zM21 11v2', // Batteria
  'M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8M12 2.500v2M12 19.500v2M2.500 12h2M19.500 12h2M5.300 5.300l1.400 1.400M17.300 17.300l1.400 1.400M5.300 18.700l1.400-1.400M17.300 6.700l1.400-1.400', // Luminosita'
  'M3 7.500h4l2-3h6l2 3h4v12H3zM12 9.500a3.500 3.500 0 1 0 0 7a3.500 3.500 0 1 0 0-7', // Fotocamera
  'M10.500 4l2 5.500l5.500 2l-5.500 2l-2 5.500l-2-5.500l-5.500-2l5.500-2zM18.500 3v4M16.500 5h4', // Wolmuti AI
  'M12 3v9M7 6.200a8 8 0 1 0 10 0', // Spegni
  'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z', // Tutti i programmi
  'M10 4H4v16h6M9 12h11M16 8l4 4l-4 4', // Esci
  'M4 12a8 8 0 1 0 2.500-5.800M4 3v5h5', // Riavvia
  'M6 17V11a6 6 0 0 1 12 0v6l2 2H4zM10 21h4M12 3v2', // Campanella
  'M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6', // Registra
  'M8 11a4 4 0 1 0 0 8a4 4 0 1 0 0-8M11 12.500l9-9M16 7.500l3 3M14 9.500l2 2', // Chiave
  'M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16M12 8v4.500l3 2', // Orologio
  'M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M6 11a6 6 0 0 0 12 0M12 17v4M9 21h6', // Microfono
  'M7 19a4.500 4.500 0 0 1-.5-9a6 6 0 0 1 11.500 1.500a3.800 3.800 0 0 1-.5 7.500z', // Nuvola (meteo)
  'M8 3h8v18H8zM11 18h2', // Telefono
  'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M8.500 14.500c2 2.500 5 2.500 7 0M9 9.500h.01M15 9.500h.01', // Faccina
  'M3 5h18v12H3zM8 21h8M12 17v4', // Schermo
  'M2.500 12c3-5.500 6-7 9.500-7s6.500 1.500 9.500 7c-3 5.500-6 7-9.500 7s-6.500-1.500-9.500-7M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6', // Occhio
];
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  for (const [n, spesso, file] of [[24, 2, 'icone.bin'], [40, 1.65, 'icone40.bin']]) {
  const out = await p.evaluate(([icone, n, spesso]) => icone.map((d) => {
    const c = document.createElement('canvas');
    c.width = c.height = n;
    const g = c.getContext('2d');
    g.scale(n / 24, n / 24); g.lineWidth = spesso; g.lineCap = g.lineJoin = 'round';
    g.stroke(new Path2D(d));
    const q = g.getImageData(0, 0, n, n).data;
    return Array.from({ length: n * n }, (_, i) => q[i * 4 + 3]);
  }), [icone, n, spesso]);
  fs.writeFileSync('kernel/src/' + file, Buffer.from(out.flat()));
  }
  console.log(icone.length, 'icone');
  await b.close();
})();
