# Pumpkin Hybrid para Linux

El paquete incluye el lanzador y el host nativo para Minecraft Java 26.3. Para descargar los JAR necesitas `curl` y conexión a Internet. El primer arranque necesita un compilador C accesible como `cc` para enlazar los módulos. Los arranques con la caché completa reutilizan esos módulos. El servidor funciona sin Java.

Extrae el paquete y ejecuta estos comandos desde el directorio extraído.

```bash
./pumpkin-hybrid-compat prepare-content-aot partida --worldgen --command-blocker
./pumpkin-hybrid-compat prepare-content-client cliente --instance partida
./pumpkin-hybrid-compat run-content-aot partida ./pumpkin-hybrid-content-host 25596
```

Configura en tu lanzador de Minecraft un perfil 26.3 con Fabric Loader 0.20.1, elige `cliente` como directorio de juego y conecta a `127.0.0.1:25596`. El perfil instala Every Mining Dimension, Amplified Nether y Simple Playtime Command junto con plugins Bukkit. Desde la consola, `stop` guarda el mundo. Para reabrirlo, repite el último comando.

Si la instancia carga modelos de entidades Filament admitidos, el servidor genera y ofrece el paquete de recursos al conectar por Java 26.3. El cliente puede aceptarlo desde Minecraft. La descarga usa el mismo puerto que el juego para conexiones directas.

Para dejarlo como servicio, el paquete trae `pumpkin-hybrid.service`. Cópialo a `/etc/systemd/system/` y ajusta en él el usuario, el directorio y el puerto. Después ejecuta `systemctl daemon-reload` y `systemctl enable --now pumpkin-hybrid`. `systemctl stop pumpkin-hybrid` guarda el mundo antes de parar. Haz el primer arranque a mano, con los comandos de arriba: el que compila los módulos necesita `cc`. El servidor reparte cada tick entre varios hilos, así que conviene que en la misma máquina no corran otras cargas que ocupen todos los núcleos.

Puedes editar `partida/pumpkin.toml` después del primer arranque. Para una selección propia, crea otra carpeta con `mods/` y `plugins/`, copia los JAR admitidos y usa `check-content-aot` para comprobar el inventario. `BUILD-INFO` identifica las revisiones del código con las que se compilaron los binarios. [Código y matriz de compatibilidad](https://github.com/brunoulis/Pumpkin-Hybrid/tree/feature/compat-runtime/pumpkin-hybrid-compat)
