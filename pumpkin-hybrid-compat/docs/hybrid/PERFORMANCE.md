# Medición del consumo

El banco de pruebas Linux prepara tres líneas base con el mismo binario optimizado de Pumpkin. La primera ejecuta Pumpkin solo, la segunda añade PatchBukkit y LuckPerms, y la tercera incorpora Fabric Loader y Teleport Commands. Los dos últimos perfiles ejecutan extensiones en una JVM de referencia. Se requiere un entorno con la preparación de [PatchBukkit](NATIVE.md) y [Fabric](TELEPORT.md).

Prepara tres directorios de prueba con la misma copia del mundo, semilla y configuración de red. Las instancias se arrancan secuencialmente y pueden usar el mismo puerto de loopback. Usa los mismos valores de heap Java en los dos perfiles que incorporan PatchBukkit. Deja listas las cachés de Paper y dependencias Java para que la red quede fuera de la medición.

```bash
python3 benchmarks/idle.py /ruta/al/binario/pumpkin \
  --vanilla /ruta/a/vanilla \
  --patchbukkit /ruta/a/patchbukkit \
  --fabric /ruta/a/fabric \
  --logs /ruta/nueva/a/logs > idle-results.json
```

Por defecto el programa rota el orden durante tres rondas. En cada instancia espera al cargador correspondiente, da 15 segundos de estabilización y mide 30 segundos con cero jugadores. La salida JSON contiene el tiempo desde el lanzamiento hasta el mensaje de disponibilidad, la mediana de RSS durante la ventana, el máximo de RSS desde el arranque y el CPU como porcentaje de un núcleo lógico. Los valores de P50, P95 y P99 provienen de los últimos 100 ticks registrados por el propio motor al acabar la ventana. La JVM embebida forma parte del proceso medido. El arranque medido parte del binario de Pumpkin y excluye la comprobación previa del lanzador.

Esta comparación establece el coste fijo de los perfiles de referencia. Para medir el coste por jugador y por mod hace falta repetir con la misma carga, movimientos y acciones. La comparación de la arquitectura AOT requiere módulos nativos ejecutables y un escenario equivalente en Fabric, Paper o Arclight.

## Resultados en reposo del 18 de noviembre de 2026

Tres rondas en Linux 7.3.4-1-cachyos sobre un Intel Core i7-9750H de 12 hilos. Los perfiles usaron Pumpkin 26.3 optimizado, semilla `1` y cero jugadores. Para los dos perfiles de referencia Java se configuró un heap inicial de 256 MiB y un máximo de 1 GiB. Las nueve ejecuciones alcanzaron 20 TPS y entregaron 100 muestras de tick al final de cada ventana. Se confirmó en los logs el inicio de LuckPerms en seis ejecuciones y el registro de Teleport Commands en tres.

| Perfil | Arranque (s) | RSS durante la ventana (MiB) | Pico RSS (MiB) | CPU (% de un núcleo) | MSPT | P50 (ms) | P95 (ms) | P99 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Pumpkin sin extensiones | 0,102 | 78,7 | 78,7 | 1,33 | 0,16 | 0,16 | 0,22 | 0,26 |
| Pumpkin + PatchBukkit + LuckPerms, JVM | 9,216 | 1 067,3 | 1 067,3 | 3,33 | 0,32 | 0,32 | 0,40 | 0,49 |
| Pumpkin + PatchBukkit + LuckPerms + Fabric Loader + Teleport Commands, JVM | 10,616 | 1 037,2 | 1 037,3 | 3,30 | 0,33 | 0,33 | 0,44 | 0,53 |

Cada celda representa la mediana de las tres rondas de su perfil. Los resultados corresponden a una carga de reposo y excluyen el compilador y la ejecución AOT.

## Perfiles AOT en reposo

Usa el mismo binario `pumpkin-hybrid-host` compilado con `cargo build --locked --release -p pumpkin-hybrid-host` para los dos perfiles. Copia el mismo mundo y la misma configuración a dos directorios. Arranca cada uno una vez y ejecuta `stop` después de que el servidor anuncie que está listo. En el primero pasa el JAR de Teleport Commands. En el segundo añade `--bukkit` y el JAR de HNoJoinMessage. Esto deja los módulos nativos preparados en la caché de cada instancia. [JAR y arranque](../../README.md#piloto-aot-en-pumpkin-263)

```bash
python3 benchmarks/idle.py /ruta/al/binario/pumpkin-hybrid-host \
  --aot-teleport /ruta/a/teleport \
  --aot-hybrid /ruta/a/hybrid \
  --teleport-jar /ruta/teleport_commands-merged-26.3-v1.3.5.jar \
  --bukkit-jar /ruta/HNoJoinMessage-1.0.0.jar \
  --logs /ruta/nueva/a/logs > idle-aot-results.json
```

El banco exige caché caliente durante las mediciones AOT. Para incluir los perfiles previos en la misma ejecución, pon el binario estándar de Pumpkin como primer argumento y especifica el del piloto en `--aot-binary`. Los resultados se interpretan por perfil y carga funcional. Los perfiles anteriores ejecutan funcionalidades distintas a los casos nativos actuales.

### Resultados AOT del 18 de noviembre de 2026

Se usó el mismo host optimizado con Rust 1.100.0 en Linux 7.3.4-1-cachyos, Intel Core i7-9750H de 12 hilos, copias del mismo mundo y cero jugadores. Se verificaron tres rondas alternadas por perfil, con 15 segundos de estabilización y ventanas de 30 segundos. Las seis ejecuciones reutilizaron los módulos esperados, se mantuvieron en 20 TPS y terminaron guardando el mundo.

| Perfil AOT | Arranque (s) | RSS durante la ventana (MiB) | Pico RSS (MiB) | CPU (% de un núcleo) | MSPT | P50 (ms) | P95 (ms) | P99 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Método de Teleport Commands | 0,102 | 74,5 | 74,5 | 1,37 | 0,18 | 0,17 | 0,25 | 0,46 |
| Método de Teleport Commands y callbacks de HNoJoinMessage | 0,101 | 74,4 | 74,4 | 1,40 | 0,19 | 0,19 | 0,27 | 0,35 |

Las celdas muestran las medianas de las tres rondas. El arranque se sondeó cada 100 ms. Estas cifras miden el coste fijo de mantener cargados los módulos con caché caliente. El coste de ejecutar callbacks y comandos con jugadores requiere una carga que los invoque.
