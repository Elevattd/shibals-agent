# Changelog — agente

Todos los cambios notables de `shibals-agent` (el agente de PC) se anotan acá. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y las versiones,
[SemVer](https://semver.org/lang/es/). Versión en inglés: [`docs/en/CHANGELOG.md`](../en/CHANGELOG.md).

## [Sin publicar]

### Agregado

- Armar la partida desde el celular: lee las colas disponibles del cliente (una vez por
  sesión) y los amigos conectados (solo cuando se piden), crea el lobby de una cola o una
  personalizada de cuatro plantillas fijas, elige las dos líneas, invita amigos y busca o
  cancela la búsqueda. Solo acepta colas y amigos que leyó él mismo: los amigos salen con un id
  opaco al azar y el `summonerId` nunca sale de la PC. Sigue el lobby por su evento (solo llega
  estando en un lobby) y no escucha el chat.
- Agente de bandeja en Rust + Tauri 2: arranca sin ventana, en modo eficiencia de
  Windows y con prioridad baja. Ícono gris sin cliente, verde conectado y verde oscuro en
  partida; menú con "Diagnóstico" y "Salir".
- Detecta el cliente de LoL sin polling: lee la carpeta de instalación del archivo de Riot
  (`product_settings.yaml`) y vigila el `lockfile`. Si no encuentra la carpeta, busca el proceso
  del cliente cada 10 s.
- Conexión con el LCU por HTTPS y WebSocket confiando solo en la raíz de Riot y solo para
  `127.0.0.1`; reintenta con espera creciente si el cliente todavía está arrancando.
- Modo dormido en partida: suelta todo menos la fase, recorta su memoria y se despierta solo al
  terminar la partida.
- Ventana de diagnóstico con el modo y la fase en vivo; se crea al abrirla y se destruye al
  cerrarla.
- Logs en `%LOCALAPPDATA%\Shibals\logs` (diarios, 3 archivos, 1 MB por día como mucho, nunca la
  clave del LCU). `SHIBALS_LOG=debug` para más detalle.
- Vinculación de la PC con un código, como un Smart TV: sin token guardado, el
  agente pide un código al server, abre la web para confirmarlo y muestra el código grande en
  una ventana de vinculación. El token se guarda cifrado con DPAPI en
  `%LOCALAPPDATA%\Shibals\device.bin`; la bandeja dice "Vinculada a <nombre de la PC>".
- Canal en vivo con el server: WebSocket saliente con `wss://`, saludo
  (`hello`), estado del cliente de LoL al cambiar (el primero sin demora, las ráfagas de 50 ms
  juntas), latido cada 30 s (60 s en partida), reconexión con espera creciente y azar (1 s a
  60 s) y respuesta al comando `ping`. Si la PC se desvincula desde la web, borra su token y
  vuelve a pedir un código.
- Variable `SHIBALS_SERVER_URL` con la dirección del server. `http://` solo se acepta para esta
  misma PC (el token de la PC no viaja nunca sin cifrar por internet).
- Ítem "Vinculación" en el menú de la bandeja.
- Partida encontrada: comandos `accept-ready-check` y `decline-ready-check`, y el
  estado suma el ready check (qué respondió el jugador y los segundos que quedan) y el tiempo en
  cola.
- Auto-aceptar: con la preferencia de la cuenta activa (mensaje `settings` del server), la PC
  acepta sola a los 2 s de saltar la partida si nadie respondió, aunque el celular esté apagado.
  La bandeja muestra "auto-aceptar activo".
- Champ select: manda al server la etapa, el tiempo que queda (corregido con la
  hora del LCU), la acción en curso del jugador, los equipos (solo celda, posición y
  campeón), los bans y los campeones permitidos, sin los baneados ni los ya confirmados.
- Comandos `hover-champion` y `lock-champion`: el agente busca él mismo la acción del
  jugador, revisa la lista del LCU y rechaza con `not-your-turn` o `champion-not-allowed`
  sin tocar el cliente.
- Instalador de Windows: `Shibals-Setup-<versión>.exe` (NSIS, < 10 MB), en
  castellano y con la marca Shibals, por usuario y sin pedir administrador; baja WebView2 solo si
  falta. Queda arrancando con Windows (opción "Arrancar con Windows" en la bandeja) y el
  desinstalador borra `%LOCALAPPDATA%\Shibals`.
- Instancia única: abrir Shibals con el agente corriendo trae la ventana de vinculación.
- Actualizaciones firmadas: al arrancar y cada 6 h (nunca en partida) el agente busca
  una versión nueva en el server, verifica su firma con la clave pública del proyecto y la instala
  sola con el cliente cerrado, sin lobby o en el lobby. Rechaza y registra una sin firma válida o
  que se baja de otro host.
- `npm run release` y `npm run release:upload`: arman el instalador firmado, su firma y
  el `latest.json`, y los copian a `DOWNLOADS_DIR`.
- Hechizos y runas: comandos `set-summoner-spells` y `set-rune-page`, solo en la
  champ select. Las runas van siempre a una página propia "Shibals" (la edita o la crea); si no
  hay lugar contesta `rune-pages-full` y no borra ninguna página del jugador.
- Skins y chromas: con el campeón confirmado, el agente lee el carrusel del cliente
  **una vez por campeón** (otra si cambia, como en un reroll de ARAM) y manda en el estado las
  skins y chromas desbloqueados (`mySkins`, solo ids y colores) y la elegida (`selectedSkinId`).
  Comando `select-skin`: solo con un id desbloqueado; si no, `skin-not-owned` sin tocar el
  cliente (el cliente contesta 2xx a una skin bloqueada y no hace nada).
- Runas recomendadas: con el campeón del jugador (intención, marcado o confirmado), el
  agente pide **una vez por combinación** de campeón, posición y mapa las runas recomendadas del
  cliente y las manda en el estado (`recommendedRunes`, hasta 3, solo ids). El mapa se lee una vez
  por selección; la caché guarda las últimas 8 combinaciones y se vacía al salir. Comando
  `apply-recommended-runes { index }`: escribe en "Shibals" la recomendación de su propio estado
  (sin tocar los hechizos); sin esa recomendación contesta `recommendation-not-found`.
- Código abierto con licencia MIT.
- Instalador firmado para Windows (editor "SignPath Foundation"): se compila y se firma en GitHub
  Actions con SignPath (el agente, el desinstalador, los plugins de NSIS y el instalador), así
  Smart App Control no lo bloquea. Free code signing provided by SignPath.io, certificate by
  SignPath Foundation.
- `npm run release:from-ci -- <instalador>`: comprueba la firma de Windows, la versión y el
  tamaño del instalador firmado en CI, lo firma para el updater y arma `release\<versión>\`.
- Workflow `verify` en GitHub (cada push y PR) y tests de los scripts de publicación en
  `npm run verify`.

### Cambiado

- `npm run release` queda para pruebas: arma el instalador sin firma de Windows.
