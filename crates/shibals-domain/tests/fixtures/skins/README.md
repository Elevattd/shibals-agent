# Carrusel de skins

`real-carousel-jhin.json`: respuesta real de `GET /lol-champ-select/v1/skin-carousel-skins` (paso
0, 30/11/2026, partida personalizada con Jhin confirmado). Sin datos de la cuenta: el carrusel no
trae nombres ni ids del jugador; se sacó además el bloque `ownership` de cada skin (repite lo
mismo que `unlocked`).

- 14 skins; 8 desbloqueadas (con la base) y 28 chromas desbloqueados.
- Los chromas vienen en **`childSkins`** (con `parentSkinId`, `colors` y `unlocked`); `chromas`
  llega vacío.
- Hay skins bloqueadas con chromas (todos bloqueados) y chromas bloqueados de skins desbloqueadas
  (los de botín, como "Rubí").
