# Raíz de Riot

Acá va `riotgames.pem`, la raíz pública con la que Riot firma el certificado del LCU. Se baja de
`https://static.developer.riotgames.com/docs/lol/riotgames.pem` y se versiona. `src/riot_tls.rs` la incluye en el binario (`include_bytes!`): sin
este archivo el crate no compila.
