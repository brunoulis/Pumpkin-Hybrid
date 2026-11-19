# Hoja de ruta native-first

Cada hito se verifica y queda en un commit de `feature/compat-runtime`. El compilador, el runtime y sus adaptadores se desarrollan en este crate independiente. Pumpkin conserva la simulación y el estado del mundo.

## 0. Evidencia y diseño

- Consultados Graphify y el código de Pumpkin para verificar el tick, la carga de plugins, la API de eventos y los puntos de mutación del mundo.
- Probados tres tamaños de mod con LuckPerms sobre Arclight 1.21.1. Verificados como referencia una fusión de orbes, la cocción en una olla, una red cinética y la persistencia. [Resultados Arclight](REFERENCE.md)
- Probados Teleport Commands Fabric y LuckPerms dentro de un entorno Java auxiliar con Pumpkin 26.3 propietario del mundo. Verificados `/sethome`, `/home`, cambios de permisos y reinicio. Este entorno fija el resultado esperado para el futuro piloto nativo. [Resultados con JVM](TELEPORT.md)
- Investigadas alternativas AOT y propuesta una IR tipada y una prueba con Cranelift a partir de bytecode de un mod original. Verificada la referencia Java para los casos normales y extremos del método inicial. [Investigación y prueba propuesta](AOT.md)

## 1. Primer módulo AOT sin JVM

Verificado un módulo de `roundedBlockPos` emitido a partir del JAR de Teleport Commands. El prototipo pasa la prueba diferencial, deja evidencia de la carga del ELF y detecta cambios de JAR y corrupción de caché. Los siguientes pasos extienden el compilador hacia el servidor y sirven para verificar invalidación con versiones y opciones adicionales. [Resultado y alcance](AOT.md)

1. Leer el JAR fijado de Teleport Commands y resolver automáticamente un método real con descriptor exacto. Conservar los offsets de bytecode para los diagnósticos.
2. Verificar la pila, los tipos y la inicialización de objetos del subconjunto de prueba. Traducir a la IR y emitir un objeto con Cranelift.
3. Publicar el módulo y su manifiesto. Cargar y ejecutar desde un proceso Rust sin `java` ni `libjvm`, mediante la interfaz de compatibilidad versionada.
4. Aprobar únicamente cuando el módulo supere toda la tabla diferencial de Java, los rechazos de bytecode incompatible y las pruebas de caché, integridad y ABI. Registrar tiempo de compilación fría y reutilización en caliente. [Casos y criterios](AOT.md)

## 2. Primer perfil nativo de juego

- `pumpkin-hybrid-host` incorpora el ELF del piloto al proceso de Pumpkin 26.3. El comando `/aotblockpos` ejercita la lectura de coordenadas del motor y la respuesta al jugador. Los comandos del JAR, sus permisos y su almacenamiento son el siguiente contrato del mod. [Integración AOT](AOT.md)
- Verificados los callbacks de HNoJoinMessage 1.0.0 junto al método AOT de Teleport Commands en el mismo Pumpkin 26.3. Al descargar el plugin reaparecieron los anuncios. Este caso demuestra eventos de Bukkit y ejecución de ambos módulos. Quedan el flujo nativo de los comandos del mod y la autorización que conecta ambas extensiones. [Prueba con cliente](AOT.md#traducción-del-plugin-y-ejecución-en-pumpkin)
- Verificada la búsqueda de un punto seguro de Teleport Commands contra bloques reales de Pumpkin. El código nativo preserva el orden de búsqueda y usa el motor para las lecturas. [Búsqueda AOT](AOT.md#búsqueda-nativa-con-lecturas-del-mundo)
- Verificado `/worldspawn` con un cliente real. El ELF selecciona el destino y Pumpkin mueve al jugador. El JAR Bukkit de HNoJoinMessage coexistió en la instancia. [Prueba de /worldspawn](AOT.md#worldspawn-en-pumpkin)
- Verificado el cruce entre el comando de Teleport Commands y el filtro de CommandBlocker en Pumpkin 26.3. Un cliente real comprobó denegación, permiso de excepción y descarga del plugin tras reiniciar con la caché caliente. [Autorización de /worldspawn](AOT.md#autorización-de-worldspawn-con-commandblocker)
- Verificados `/sethome` y `/home` en el Overworld sin JVM en el servidor. El cliente volvió a ambos hogares después del reinicio y el host conservó los warps y jugadores del JSON original. [Hogares persistentes](AOT.md#hogares-persistentes-en-pumpkin)

1. Extender el runtime a los objetos, llamadas y bibliotecas del flujo mínimo de comandos. Resolver un JAR Fabric y un JAR Bukkit originales de pivote. Implementar las transformaciones necesarias para esos binarios y sus dependencias antes de compilar.
2. Conectar ciclo de vida, comandos, permisos y persistencia. Pumpkin valida y ejecuta teletransportes, obtiene la posición y controla el orden de eventos. Las escrituras de cada extensión y las mutaciones del mundo tienen propietarios explícitos.
3. Umbral funcional del servidor. Un cliente real entra al mismo mundo Pumpkin, usa una acción originada en el módulo del mod y observa que el módulo del plugin la permite o deniega. Los dos JAR se compilan automáticamente y los dos artefactos ejecutados son nativos. Repetir después de reiniciar con caché caliente y sin JVM disponible.

## 3. Compatibilidad incremental

- Clumps 26.3.2 es el primer candidato de contenido para Fabric 26.3. El host experimental ejecuta en ELF la combinación del mapa y la reducción del total. Se probaron orbes nuevos que se fusionaron durante el tick, la recuperación tras reiniciar y la recogida de 10 XP con un cliente real en Pumpkin sin JVM. El lanzador prepara y activa el perfil con `--clumps`. Quedan la fusión al generar XP y Mending. [Referencia Fabric](REFERENCE.md#clumps-en-la-referencia-fabric-263) · [Fusión experimental](AOT.md#fusión-experimental-de-orbes-nuevos-en-pumpkin)
- Extender Fabric a contenido y API de eventos. Mantener casos verificables para fusión y NBT, cocción e inventario, y red cinética, entidades de bloque y sincronización del cliente.
- La referencia Fabric 26.3 ejecuta juntos a Clumps, Farmer’s Delight Refabricated y Tech Reborn. Conservó el arroz cocinado, la energía del generador y el orbe fusionado tras reiniciar. Tech Reborn es el caso de maquinaria para este perfil. Create conserva su caso de red cinética en Arclight 1.21.1. Se comprobó la transición de un tick de la olla para preparar su siguiente prueba AOT. [Referencia Fabric con tres mods](REFERENCE.md#tres-mods-en-una-instancia-fabric-263) · [Transiciones de cocción](REFERENCE.md#transiciones-de-cocción-en-un-tick)
- El ELF de Farmer’s Delight reproduce las decisiones de progreso y salida de la olla. El adaptador lee las recetas del JAR y reproduce en el inventario NBT la cocción de arroz y estofado de champiñones. [Recetas e inventario](AOT.md#recetas-e-inventario-de-la-olla)
- Fabric 26.3 confirmó los 24 estados de la olla y los registros que anuncia al cliente. En el borrador aislado de registros dinámicos, Pumpkin colocó la olla con su ID textual original, cocinó arroz durante el tick y recuperó la entidad, el inventario y `support=handle` tras reiniciar sin JVM. Un cliente real recibió las variantes de la olla usando el mapa generado por Pumpkin en el arranque. [Ensayo en Pumpkin](AOT.md#tick-y-reinicio-en-un-mundo-de-pumpkin) · [Conexión Fabric](REFERENCE.md#conexión-experimental-de-un-cliente-fabric)
- En Fabric Java y en Pumpkin se verificó la apertura de la olla con clic derecho, el arroz visible en la ranura 8, la recogida con el cursor y la retirada del resultado del inventario del servidor. Quedan los clics rápidos, la experiencia al recoger, el recetario y ampliar el flujo a una instancia de instalación conjunta. [Contrato del menú](REFERENCE.md#menú-y-recogida-en-la-referencia-fabric)
- Tech Reborn produce energía y la transfiere a una unidad de baja tensión adyacente durante el tick de Pumpkin junto a Farmer’s Delight. Se verificaron combustibles, límites de transferencia, rechazo por la cara de salida y persistencia en Anvil. Un cliente Fabric reconoció ambos bloques y sus entidades en el mismo mundo. Quedan la interfaz del generador y la carga de baterías. [Generador](AOT.md#generador-de-combustible-sólido) · [Transferencia directa](AOT.md#transferencia-directa-de-tech-reborn) · [Referencia Fabric](REFERENCE.md#transferencia-a-la-unidad-de-baja-tensión)
- El ELF de `CableTickManager` ejecuta el reparto en redes de estaño de Pumpkin. Las pruebas cubren ambos órdenes de registro, redes de varios tramos, ramificación, rotura y recarga en Anvil. Quedan la paridad del orden de carga con Fabric, otros tipos de cable y las mediciones de redes grandes. [Red de estaño](AOT.md#red-de-estaño-en-pumpkin) · [Oráculo Fabric](REFERENCE.md#transporte-por-cable-de-estaño)
- Clumps, Farmer’s Delight, Tech Reborn y HNoJoinMessage se probaron en un proceso Pumpkin sin JVM. Un cliente Fabric recogió 10 XP de un orbe fusionado y arroz de la olla. En esa sesión, el depósito acumuló energía y el plugin suprimió los anuncios. El lanzador descarga los cuatro JAR y verifica sus hashes. El mismo mundo recuperó el orbe, la experiencia, el inventario y la energía con caché caliente. Quedan las mediciones del conjunto y extender el alcance de juego de los mods. [Ensayo con tres mods y un plugin](AOT.md#tres-mods-fabric-y-un-plugin-bukkit-en-pumpkin)
- Incorporar adaptadores Forge y NeoForge, con un cargador por instancia. Los Mixins, transformaciones de bytecode y mappings se validan por perfil. Ampliar Bukkit, Spigot y Paper por contratos observados.
- Añadir despacho virtual, inicialización de clases, memoria gestionada, excepciones y bibliotecas Java según el corpus. Incorporar reflexión, monitores y carga dinámica con pruebas diferenciales propias.
- Revisar extensiones sin soporte y emitir motivos accionables. Si se estudia un fallback JVM, documentar su coste y sus resultados por separado.

## 4. Consumo, rendimiento y publicación

Comparar el motor nativo con Fabric, Paper y Arclight bajo el mismo hardware, escenario, versión y carga en la medida en que los perfiles permitan equivalencia. Registrar TPS, MSPT y percentiles, CPU, RSS, asignaciones, pausas de GC o gestión equivalente, arranque, coste del runtime y tiempos de compilación y caché. Probar comportamiento y persistencia con la misma carga. El [banco de pruebas](PERFORMANCE.md) ya registra el coste fijo de los perfiles de referencia y de los dos perfiles AOT con la caché caliente.

El perfil nativo de contenido se midió con 64 redes y 512 tramos contra Fabric 26.3, importando los mismos mundos. Los 64 depósitos recibieron la misma energía por tick. Pumpkin usó 90,8 MiB y 1,12 ms por tick. Fabric usó 699,1 MiB y 0,80 ms por tick. Quedan el perfilado del coste de red y las pruebas con jugadores conectados. [Metodología y resultados](PERFORMANCE.md#redes-activas-de-tech-reborn-en-fabric-263-y-pumpkin)
