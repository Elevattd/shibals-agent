# Política de privacidad / Privacy policy

Última actualización / Last updated: 2026-12-01

## Castellano

Shibals es un agente de PC que conecta el cliente de League of Legends de esta PC con la cuenta
de Shibals de su dueño, para manejarlo desde el celular. Las cuentas de Shibals son solo por
invitación.

**Qué lee en la PC.** El archivo `lockfile` del cliente de League of Legends (para hablar con
él en `127.0.0.1`) y, a través del cliente: la fase de juego, la selección de campeones, las
runas, los hechizos, las skins, las colas disponibles, el lobby y, solo cuando el dueño lo pide
para invitar, la lista de amigos conectados. No lee el chat, la tienda, el saldo ni nada dentro
de la partida.

**Qué manda fuera de la PC.** Solo al server de Shibals para el que se compiló, por una conexión
cifrada: el nombre de la PC (al vincularla), el estado de la partida y los ids que el celular
necesita (campeones, posiciones, runas, hechizos, skins, colas), y los Riot ID de los miembros del
lobby y de los amigos conectados cuando el dueño los pide para invitar (cada amigo va con un id
al azar). **Nunca** manda la clave del cliente, el `puuid` ni el `summonerId`. No manda
telemetría, publicidad ni datos a terceros.

**Qué guarda en la PC.** El token que vincula la PC con la cuenta, cifrado con DPAPI de Windows
(solo lo puede leer el mismo usuario de Windows), y logs locales de diagnóstico (3 días como
mucho, sin claves ni tokens). Desinstalar el agente los borra.

**Qué guarda el server.** La cuenta del dueño, sus PCs vinculadas (nombre, versión y última
conexión) y sus preferencias. El estado de la partida y las listas de colas y amigos se
reenvían al celular y no se guardan.

**Cómo borrar los datos.** Desinstalar el agente borra lo de la PC; desvincular la PC desde la
web borra su token del server. Para borrar la cuenta, pedíselo al administrador que te invitó.

**Contacto.** Issues de este repositorio en GitHub.

Shibals no está respaldado por Riot Games y no refleja los puntos de vista de Riot Games ni de
nadie oficialmente involucrado en la producción o gestión de League of Legends. League of
Legends y Riot Games son marcas registradas de Riot Games, Inc.

## English

Shibals is a PC agent that connects this PC's League of Legends client with its owner's Shibals
account, so it can be driven from a phone. Shibals accounts are invite-only.

**What it reads on the PC.** The League of Legends client `lockfile` (to talk to it on
`127.0.0.1`) and, through the client: the game phase, champion select, runes, summoner spells,
skins, available queues, the lobby and, only when the owner asks to invite someone, the list of
online friends. It does not read chat, the store, balances or anything inside a match.

**What leaves the PC.** Only to the Shibals server it was built for, over an encrypted
connection: the PC name (when pairing), the game state and the ids the phone needs (champions,
positions, runes, spells, skins, queues), and the Riot IDs of lobby members and of online friends
when the owner asks to invite them (each friend goes out with a random id). It **never** sends
the client password, the `puuid` or the `summonerId`. No telemetry, ads or third-party data
sharing.

**What it stores on the PC.** The token that pairs the PC with the account, encrypted with
Windows DPAPI (only the same Windows user can read it), and local diagnostic logs (at most 3
days, no passwords or tokens). Uninstalling the agent deletes them.

**What the server stores.** The owner's account, their paired PCs (name, version and last
connection) and their preferences. Game state and the queue and friend lists are relayed to the
phone and not stored.

**How to delete data.** Uninstalling the agent deletes what is on the PC; unpairing the PC from
the web deletes its token on the server. To delete the account, ask the administrator who
invited you.

**Contact.** This repository's GitHub issues.

Shibals isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or
anyone officially involved in producing or managing League of Legends. League of Legends and Riot
Games are trademarks or registered trademarks of Riot Games, Inc.
