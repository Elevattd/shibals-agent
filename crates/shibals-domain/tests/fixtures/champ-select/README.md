# Sesiones de la champ select

Respuestas de `GET /lol-champ-select/v1/session` (y `data` de su evento WAMP), anonimizadas:
nombres (`JUGADOR`/`TAG`), `puuid`, `summonerId`, ids ofuscados, `gameId`, el `id` de la sesión
y el chat están reemplazados.

**Reales** (30/11/2026: partida personalizada con draft, el jugador en la celda 0 y
cuatro bots en su equipo, que ya tienen campeón y no tienen acciones):

- `real-bans-start.json`: arrancan los bans (34 s); la transición `phase_transition` (celda `-1`)
  ya está hecha y el ban del jugador en curso, sin campeón.
- `real-bans-hovering.json`: el jugador marcó un campeón en su ban.
- `real-picks-hovering.json`: ban hecho; el pick del jugador en curso con un campeón marcado (que
  además aparece como `championPickIntent` de su celda).
- `real-finalization.json`: todos eligieron; la finalización dura 60 s.

**Armadas** con la misma forma, para casos que la personalizada no tuvo (bans del rival, turno de
otro, intención declarada, selección a ciegas sin tope):

- `bans-my-turn.json`, `picks-other-turn.json`, `picks-my-turn.json`, `finalization.json`.
