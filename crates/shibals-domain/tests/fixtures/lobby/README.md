# Fixtures del lobby

Respuestas del cliente de LoL (en inglés, región LA2) leídas el 01/12/2026:

- `real-queues.json`: `GET /lol-game-queues/v1/queues` (90 colas), recortada a los campos que
  importan. La respuesta entera pesa ~155 KB.
- `real-friends.json`: `GET /lol-chat/v1/friends`, 8 de los 38 amigos (los 3 conectados, 4
  desconectados y uno de otra región con `summonerId: 0`). Anonimizada: nombres, tags, `puuid`,
  `summonerId`, ids y la presencia (`lol.pty`) son de mentira.
