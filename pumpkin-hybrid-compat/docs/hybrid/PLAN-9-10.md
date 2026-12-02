# Plan de las filas 9 y 10

Este plan fija cuándo se consideran cerradas las filas 9 («Compilador y contratos de ejecución generales») y 10 («Cobertura de los cargadores») de la [hoja de ruta](ROADMAP.md). También ordena el trabajo en fases verificables. Cada fase termina con una comparación diferencial con la JVM, clippy, las pruebas y un commit en `feature/compat-runtime`.

## Punto de partida (25-11-2026)

| Medida | Valor |
| --- | --- |
| Métodos de Minecraft 26.3 compilados | 497 |
| Métodos de Minecraft idénticos a la JVM | 421 (19 690 casos, 0 diferencias) |
| Fixture del frontend | 237 métodos idénticos (11 107 casos) |
| Plugins (CommandWhitelist, Chunky, LuckPerms) | 21, 10 y 12 métodos idénticos |
| Mods del corpus local detenidos en el traductor | 12 (Mixins, `accessWidener`, inicializadores) |
| Perfiles nativos Forge y NeoForge | 1 mod cada uno (Random Items Command, Clumps) |

Principales rechazos en Minecraft, todos medidos con el compilador del commit `9fe884149`:

| Motivo | Métodos |
| --- | --- |
| Campo estático fuera del perfil | 1510 |
| `invokedynamic` | 1432 |
| Llamada a una clase con inicializador o de fuera del JAR | 1204 |
| Llamada a un método no compilado | 1209 |
| `new` | 835 |
| Llamada de objeto que sale de las clases simples | 663 |

## Fila 9: especificación

La fila se cierra cuando se cumplen los cinco criterios. Cada uno se comprueba con un artefacto reproducible.

1. **Semántica del frontend.** Ningún método compilado de Minecraft, del fixture ni de los plugins difiere de la JVM. Todo lo que el frontend no modela da el estado 11, nunca un resultado distinto.
2. **Cobertura.** Las categorías de la tabla anterior bajan a menos de la mitad. Al menos el 90 % de los métodos exportados de Minecraft que la JVM ejecuta fuera del juego coinciden con ella. Minecraft solo tiene unos 930 métodos estáticos exportables, así que la cifra de 1 000 métodos del primer borrador no se podía alcanzar. Los métodos que necesitan el `Bootstrap` del juego se verifican con acciones de juego (criterio 4). Estado: rechazos de 7 000 a 10, y 679 de los 754 métodos en que la JVM ejecuta algún caso coincidentes (90,05 %, compilando también DataFixerUpper, Brigadier, Guava y fastutil): criterio cumplido. Los métodos que difieren se vuelven a ejecutar solos en su propia JVM, porque el oráculo comparte los estáticos entre métodos; ninguno difiere, con los [estáticos finales plegados](AOT.md#estáticos-finales-plegados).
3. **Transformaciones.** Los Mixins y el `accessWidener` de un mod se aplican al bytecode de Minecraft antes de compilarlo, con el mismo resultado que Mixin en Fabric. La prueba es un método transformado que se compara con la JVM de la referencia Fabric. Estado: los inyectores más usados se tejen y coinciden con Mixin real en Fabric 26.3, también sobre Minecraft con Lithium: [referencia con Mixin real](AOT.md#referencia-con-mixin-real). El `accessWidener` no cambia nada en el compilador.
4. **Corpus.** Los 12 mods del corpus que hoy se detienen pasan la etapa de traducción. Al menos tres de ellos ejecutan una acción de juego comprobable en Pumpkin, igual que en Fabric 26.3. Esos 12 mods son Formations, Bigger Better End Cities, Large Ore Deposits, Repurposed Structures, Custom World Height, Flat Savanna, Ore Growth, Skniro's Nether and End Ores, The Flatworld, Alternate Current, XP Tome y First Join Message.
5. **Caché.** El módulo se invalida cuando cambian el JAR, sus dependencias, los mappings, la ABI del runtime o las opciones del compilador. Una prueba cambia cada entrada y comprueba que el módulo se recompila.

### Fases de la fila 9

| Fase | Contenido | Comprobación |
| --- | --- | --- |
| 9.1 (hecho) | Las clases cuyo `<clinit>` no compila dan el estado 11 al usarse desde otra clase, en vez de rechazar el método. | Minecraft y plugins sin diferencias, recuento de rechazos. |
| 9.2 (hecho: referencias, records y tipos opacos) | `invokedynamic` de lambdas sobre interfaces de la JDK (`Function`, `Supplier`, `Predicate`, `Consumer`, `BiFunction`, `Runnable`, `Comparator` y sus variantes primitivas), y `ObjectMethods` de los `record`. | Fixture nuevo de lambdas y records, y Minecraft. |
| 9.3 (hecho para colecciones, `StringBuilder` y `Object`) | Campos y estáticos de tipos de la JDK que el frontend ya modela (listas, mapas, `Optional`, cajas), con la barrera de escritura. | Fixture y Minecraft. |
| 9.4 (hecho) | `monitorenter`, `monitorexit` y métodos `synchronized`, con la semántica de un solo hilo de la llamada del módulo y `IllegalMonitorStateException` donde la JVM la lanza. | Fixture con bloques anidados y excepciones. |
| 9.5 | Streams secuenciales básicos: `IntStream.range`, `stream()`, `map`, `filter`, `mapToInt`, `sum`, `toList`, `collect(Collectors.toList())` y `forEach`. | Fixture y Minecraft. |
| 9.6 | Contratos de los tipos de Mojang más usados (`Identifier`, `BlockPos`, `Vec3`, `Direction`, `Mth` y `Holder`), compilados desde el JAR cuando sus inicializadores lo permitan o servidos por el motor como objetos del servidor. | Minecraft y una acción de juego. |
| 9.7 | Reflexión limitada a clases del JAR (`Class.forName`, `getSimpleName`, constructores sin argumentos) y `ServiceLoader` sobre `META-INF/services`. | Fixture y plantilla MultiLoader. |
| 9.8 (hecho: `@Inject` HEAD/RETURN/TAIL/INVOKE, `@Redirect`, `@ModifyArg`, `@ModifyExpressionValue`, `@ModifyReturnValue`, `@WrapOperation`, `@WrapMethod`, `@WrapWithCondition`, `@ModifyVariable` en `HEAD`, `@Shadow`, `@Unique`, `@Overwrite`, `@Accessor`, `@Invoker` y los marcadores; faltan `@ModifyConstant`, `@ModifyReceiver`, las expresiones de MixinExtras y `accessWidener`) | Aplicación de Mixins (`@Inject`, `@Redirect`, `@ModifyVariable`, `@Overwrite`, `@Accessor` e `@Invoker`) y `accessWidener` al bytecode, antes del frontend. | Comparación con la referencia Fabric. |
| 9.9 (hecho) | Identidad de caché por JAR, dependencias, mappings, ABI y opciones. | Prueba de invalidación. |
| 9.10 | Recorrido del corpus: los 12 mods y tres acciones de juego en Pumpkin. | Ensayos con cliente y reinicio. |

### Alcance medido de la fase 9.8

De los 4041 JAR del corpus local, incluidos los anidados, 1511 traen Mixins:

| Anotación | JAR | Usos |
| --- | --- | --- |
| `@Inject` | 1321 | 12 960 |
| `@WrapOperation` (MixinExtras) | 939 | 2784 |
| `@Accessor` | 864 | 2936 |
| `@Shadow` | 814 | 2743 |
| `@Unique` | 769 | 1710 |
| `@Redirect` | 558 | 1904 |
| `@ModifyExpressionValue` | 516 | 1506 |
| `@ModifyArg` | 483 | 1240 |
| `@ModifyVariable` | 306 | 529 |
| `@ModifyReturnValue` | 303 | 561 |
| `@WrapMethod` | 299 | 468 |
| `@Invoker` | 263 | 617 |
| `@Overwrite` | 4 | 101 |

La primera entrega cubre `@Inject` en `HEAD`, `RETURN` y `TAIL` con `CallbackInfo` y `CallbackInfoReturnable`, `@Shadow`, `@Unique`, `@Accessor` e `@Invoker`. El tejido se hace en el frontend, sobre el bytecode ya leído y antes del tipado. Después vienen `@Redirect` y `@WrapOperation` sobre `INVOKE`, y los `@Modify*`.

### Estado de la fila 9 (30-11-2026)

| Criterio | Estado |
| --- | --- |
| 1. Semántica | Cumplido: ninguna diferencia con la JVM en el fixture, Minecraft, los tres plugins y la referencia con Mixin real. |
| 2. Cobertura | Cumplido (29-11-2026). Rechazos de unos 7000 a 10, y coinciden con la JVM 679 de los 754 métodos de Minecraft que la JVM ejecuta fuera del juego (90,05 %), sin diferencias, compilando Minecraft con JOML, DataFixerUpper, Brigadier, Guava y fastutil. Lo que falta depende sobre todo del reloj o de la máquina, de netty, de expresiones regulares y de `BlockStateData`. |
| 3. Transformaciones | Cumplido para lo tejido. Los Mixins de Lithium, un mod real del corpus, se tejen en Minecraft, y los 99 métodos de `Mth` que la JVM ejecuta coinciden con Fabric y Mixin real. Lo que no se teje rechaza su objetivo. El `accessWidener` no cambia nada en el compilador, que no impone la visibilidad. |
| 4. Corpus | Cumplido (30-11-2026): los doce pasan la traducción. El último es Large Ore Deposits con ForgeEndertech, compilados desde el bytecode porque su licencia CC-BY-ND no admite un port. Arranca en Pumpkin sin desvíos, y sus comandos y los ganchos de mundo de sus Mixins responden como en Fabric. Después se añadieron la persistencia de sus `SavedData`, los mismos 7 depósitos naturales que en Fabric, la prueba de sus ganchos de jugador con un cliente y la cesión del módulo entre hilos, para que la generación no pare el tick ([Large Ore Deposits](AOT.md#large-ore-deposits-y-forgeendertech)). Antes, en curso (sondeo de arranque del 27-11-2026, con todas las dependencias: arrancan Skniro, The Flatworld, Alternate Current, Custom World Height y, desde el 27-11-2026, Bigger Better End Cities, XP Tome y Flat Savanna; los otros cinco se detienen en Mixins sobre clases internas de Minecraft o en bibliotecas sin perfil como MidnightLib, Forge Config API Port y Collective): diez de los doce pasan la traducción y ejecutan en Pumpkin una acción de juego igual que en Fabric 26.3. Son los minerales de Skniro's Nether and End Ores; el `fallOn` compilado del limo grueso de The Flatworld y su ancla dimensional, que un cliente usó con el mismo resultado en los tres viajes de ida, vuelta y columna con ancla ([anfitrión de mundo](AOT.md#anfitrión-de-mundo-en-pumpkin)); y el cable de redstone de Alternate Current. Sus Mixins sobre `RedstoneWireBlock`, `ServerLevel`, `MinecraftServer` y `Commands` se compilan como manejadores que el host llama en sus ganchos. Las potencias, las lámparas, el comando `/alternatecurrent` y la configuración coinciden en los 140 valores, en frío y en caliente ([Mixins sobre clases del servidor](AOT.md#mixins-sobre-clases-del-servidor)): [contenido registrado](AOT.md#contenido-registrado-por-inicializadores-fabric). El cuarto es Custom World Height: su Mixin sobre `DimensionType`, su inicializador con Gson y su comando de Fabric API coinciden con Fabric en el error, la respuesta, el JSON y, tras reiniciar, los límites del mundo ([Custom World Height](AOT.md#custom-world-height)). El quinto es Bigger Better End Cities: su `@Redirect` de la disposición de las ciudades del End, su generador (con piezas, cajas y el aleatorio de la estructura en el servidor) y su configuración se compilan desde el bytecode. Por el perfil, tres ciudades de hasta 27 460 bloques coinciden bloque a bloque con Fabric en frío y en caliente, salvo una escalera cuya forma vanilla recalcula al colocar la pieza ([Bigger Better End Cities](AOT.md#bigger-better-end-cities)). Antes, sin el mod, las ciudades del End de Pumpkin ya coincidían con Fabric en siete ciudades ([comparador](../../benchmarks/end_cities.py)). El sexto es XP Tome: sus objetos, que extienden `Item`, su `use`, sus componentes, su Mixin sobre el yunque y su configuración de Forge Config API Port. Un cliente Fabric guarda y devuelve experiencia con tomos de cada componente, cambia el libro antiguo por un tomo y renombra un tomo en el yunque. Coinciden con Fabric 16 de 17 valores en frío y con caché; la diferencia es la recogida de orbes del motor ([XP Tome](AOT.md#xp-tome)). El séptimo es Flat Savanna: sus funciones de densidad sustituyen las del Overworld vanilla, que se compila desde los ajustes vanilla con ellas, y su configuración pasa por Gson sobre un objeto del mod; Architectury, del que solo declara la dependencia, es una biblioteca del host. La superficie del terreno coincide con Fabric en 6 356 de 6 400 columnas en frío y en caliente, 5 570 de las 5 586 que el mod cambia ([Flat Savanna](AOT.md#flat-savanna)). El octavo es Formations: con sus inicios, sus procesadores y sus nueve colocaciones, Formations Overworld y Formations Nether generan en Pumpkin las mismas estructuras que en Fabric, salvo el color de las camas, que Fabric tampoco repite ([Formations](AOT.md#formations)). El noveno es First Join Message: su inicializador y su evento se compilan desde el bytecode, y Collective, la biblioteca de la que depende, es una biblioteca del host. El host da su configuración de `DuskConfig`, la API que el mod llama, el `ENTITY_LOAD` de Fabric API del jugador que entra y el comando `/collective`. Con un cliente Fabric, el mensaje de la primera entrada, su difusión, la etiqueta del jugador, el comando y los archivos de configuración coinciden con Fabric en 24 de 24 valores, en tres arranques ([First Join Message](AOT.md#first-join-message-y-collective)). El décimo es Ore Growth: sus cristales, recetas, configuración y ticks aleatorios corren en el host con Core Lib y Config Lib como bibliotecas del host, y coinciden con Fabric en 22 de 22 valores leídos del chunk guardado; la rotura con herramienta y el cliente quedan para una segunda etapa ([Ore Growth](AOT.md#ore-growth)). El undécimo es Repurposed Structures, con MidnightLib como biblioteca del host: su JAR real arranca en Pumpkin con sus 119 estructuras, sus 27 procesadores, sus 32 rasgos y su botín. Con el JAR real en los dos servidores, alrededor de tres mansiones coinciden 139 162 de los 140 901 bloques que el mod cambia en frío y 139 080 en caliente, y el `locate` de mansiones, monumentos, aldeas y minas es el de Fabric ([Repurposed Structures](AOT.md#repurposed-structures)). Con eso se cumple la parte del criterio que pide tres acciones de juego, y Large Ore Deposits completa la traducción. Las dependencias de los doce mods están en local (la biblioteca de Formations, Core Lib y Config Lib de SuperMartijn642, ForgeEndertech, MidnightLib, Architectury, Forge Config API Port, Collective y Fabric API). Con ellas, el sondeo del 27-11-2026 detiene en Pumpkin a Formations y Collective (First Join Message) en sus Mixins, a Large Ore Deposits en sus Mixins de generación (y detrás, ForgeEndertech), a MidnightLib (Repurposed Structures) fuera del perfil y a Ore Growth en el Mixin de `BlockStateBase`. |
| 5. Caché | Cumplido. |

### Fase 9.6: contratos de mundo (diseño, 26-11-2026)

El piloto es The Flatworld 1.1.1, que ya pasa sus Mixins y su `accessWidener` y se detiene en sus dos clases de bloque. `ThickSlimeBlock` sobrescribe `fallOn`, `getSpeedFactor` y `getJumpFactor`. `DimensionalAnchorBlock` sobrescribe `useWithoutItem`, que lleva al jugador entre el Overworld y `flatworld:flatworld` buscando un hueco seguro, o explota en el Nether y el End. Las dos usan unos 45 miembros de Minecraft.

| Pieza | Cómo se resuelve | Miembros |
| --- | --- | --- |
| Valores | Se compilan desde el bytecode de Minecraft como biblioteca, como JOML. | `BlockPos` y `Vec3i` (`offset`, `above`, `below`, `immutable`, `getX/Y/Z`, `betweenClosed`), `Vec3` |
| Objetos del servidor | Objetos del host: la llamada pasa por una tabla de funciones que Pumpkin implementa, con la semántica de vanilla. Amplía las interfaces del host a clases. | `Level` (`isClientSide`, `dimension`, `removeBlock`, `explode`, `getServer`, `damageSources`), `ServerLevel` (`getBlockState`, `setBlockAndUpdate`, `getMinY`, `getHeight`, `getChunkSource`), `BlockState` (`is`, `canBeReplaced`, `isRedstoneConductor`), `Entity` (`isShiftKeyDown`, `causeFallDamage`, `getDeltaMovement`, `setDeltaMovement`, `fallDistance`, `level`), `ServerPlayer` (`teleportTo`, `getXRot`, `getYRot`, `connection`), `MinecraftServer.getLevel`, `DamageSources.fall` |
| Constantes del registro | Claves y bloques vanilla como identificadores. | `Level.OVERWORLD/NETHER/END`, `Blocks.AIR`, `InteractionResult`, `ResourceKey.create`, `Identifier` |
| Propiedades | Un método sobrescrito que solo devuelve una constante pasa a ser propiedad del bloque registrado. | `getSpeedFactor`, `getJumpFactor` |
| Paquetes | El envío de movimiento a los jugadores que siguen a la entidad, como función del host. | `ClientboundSetEntityMotionPacket`, `ServerChunkCache.sendToTrackingPlayersAndSelf`, `ServerGamePacketListenerImpl.send` |

La comprobación es una acción de juego con cliente en Fabric y en Pumpkin: caer sobre el bloque de limo (rebote y sin daño, con daño al agacharse) y usar el ancla en el Overworld (llegada a la misma columna de `flatworld:flatworld` y ancla de vuelta).

## Fila 10: especificación

La fila se cierra cuando se cumplen los cuatro criterios.

1. **Selección del cargador.** La instancia declara un cargador (Fabric, Forge o NeoForge). El instalador rechaza los JAR de otro cargador con un mensaje que nombra el JAR y el cargador detectado.
2. **API común de Forge y NeoForge.** El runtime implementa sobre Pumpkin el bus de eventos (`IEventBus`, `@SubscribeEvent` y la prioridad), `DeferredRegister` para bloques, ítems y entidades de bloque, y la lectura de `mods.toml` con sus dependencias y versiones.
3. **Mods.** Al menos tres mods NeoForge y dos mods Forge publicados, aparte de los pilotos, pasan sus acciones de juego igual que la referencia Java, junto a un mod Fabric en otra instancia. Uno de ellos debe depender de otro mod.
4. **Fabric ampliado.** Los mods Fabric que la fila 9 desbloquee se añaden a la tabla de compatibilidad con su prueba.

### Fases de la fila 10

| Fase | Contenido | Depende de |
| --- | --- | --- |
| 10.1 | Selección del cargador por instancia y validación de los JAR. | Nada |
| 10.2 | Lectura de `mods.toml` y `neoforge.mods.toml`: dependencias, versiones y orden. | 10.1 |
| 10.3 | Bus de eventos de Forge y NeoForge sobre los eventos de Pumpkin que ya usan los perfiles de Fabric. | 9.2, 9.6 |
| 10.4 | `DeferredRegister` y registros de contenido con la paleta y la sincronización de IDs existentes. | 9.6 |
| 10.5 | Mods NeoForge 26.3 y Forge 26.3 del corpus, con referencia Java y cliente. | 10.3, 10.4, 9.8 |

### Estado de la fila 10 (02-12-2026)

| Fase | Estado |
| --- | --- |
| 10.1 | Hecha: la instancia declara `[mods] loader` en su `pumpkin.toml`, y el instalador rechaza cada JAR de otro cargador nombrando el JAR y los dos cargadores ([cargador de la instancia](AOT.md#cargador-de-la-instancia)). |
| 10.2 | Hecha: `mods.toml` y `neoforge.mods.toml` con sus dependencias, rangos de Maven, versiones de la plataforma y orden de carga; `check-loader-dependencies` ([metadatos de Forge y NeoForge](AOT.md#metadatos-de-forge-y-neoforge)). |
| 10.3 | Hecha (Double Doors y sus Mixins quedan fuera). Etapa 1, hecha: el bus en sí. Las clases `@Mod` se ejecutan como puntos de entrada, con `IEventBus`, `ModContainer` y `Dist`. Funcionan `addListener` con y sin prioridad y `register` de clases e instancias con `@SubscribeEvent`, tanto en el bus del mod como en `NeoForge.EVENT_BUS`. El orden va por prioridad y, dentro de cada una, por registro. Se cubren los eventos de ciclo de vida y `RegisterCommandsEvent`, y se prueba con el mod de prueba `busprobe`, que da el mismo orden que un servidor NeoForge 26.3.0.113 real. Etapa 2, hecha: cancelación con `receiveCanceled`, `LevelEvent` y los ticks de servidor y nivel, la entrada, login, reaparición y salida de jugadores, `BreakBlockEvent` cancelable y `NeighborNotifyEvent`; la sonda `eventprobe` da lo mismo que NeoForge real (6/6). Etapa 3, en curso: FallingTree tala un árbol en Pumpkin igual que en NeoForge real (6/6 con cliente). El coste de `NeighborNotifyEvent` baja a la mitad (unos 14,5 s de retraso con el host en debug, antes 28 s) sirviendo primero los slots de su oyente; Pumpkin sigue lanzando más notificaciones que NeoForge. Mods de Serilum, en curso: en una instancia NeoForge solo se compilan las clases que cargaría la JVM (no las copias para Fabric y Forge de un JAR multicargador), y Collective se reconoce en cualquier cargador; Villager Names da lo mismo que NeoForge real (8/8, con `EntityJoinLevelEvent` para cualquier entidad); Starter Kit también (5/5 con cliente: el kit, el comando, la reaparición y sus once ficheros); falta el mixin de Double Doors. Bus de Forge, hecho: EventBus 7 (`BusGroup`, `getBus`, `addListener`, `register`) sobre el mismo bus, con los eventos bajo sus nombres de Forge; Villager Names (8/8) y Starter Kit (5/5) dan lo mismo en una instancia Forge que en Forge 26.3-66.1.9 real ([bus de Forge](AOT.md#bus-de-eventos-de-forge)). |
| 10.4 | Hecha. `DeferredRegister` crea bloques, ítems y entidades de bloque ([registros diferidos](AOT.md#registros-diferidos-de-neoforge)):
- Crate Delight NeoForge registra sus 29 cajas con sus datos y condiciones de carga (30/30 frente a NeoForge real).
- Elevator Mod registra 16 bloques de clase propia, con estados y una entidad de bloque cuyo guardado y carga se ejecutan compilados (40/40).

Hay dos parches pequeños del motor: propiedades propias de bloques dinámicos en los comandos, y un tipo de entidad compartido por varios bloques. |
| 10.5 | Hecha. NeoForge: FallingTree, Villager Names, Starter Kit, Crate Delight y Elevator Mod. Forge: Villager Names, Starter Kit y Macaw's Trapdoors (28/28, con el `DeferredRegister` de Forge). Villager Names y Starter Kit dependen de Collective. |

### Criterios de la fila 10

| Criterio | Estado |
| --- | --- |
| 1. Selección del cargador | Cumplido (10.1). |
| 2. API común de Forge y NeoForge | Cumplido. Bus de eventos de los dos (10.3), `DeferredRegister` de bloques, ítems y entidades de bloque en NeoForge y de bloques e ítems en Forge (10.4), y `mods.toml` con dependencias y versiones (10.2). |
| 3. Mods | Cumplido. NeoForge: FallingTree, Villager Names, Starter Kit, Crate Delight y Elevator Mod. Forge: Villager Names, Starter Kit y Macaw's Trapdoors. Todos se comparan con el servidor Java real. Villager Names y Starter Kit dependen de Collective. Los mods Fabric del corpus se prueban en otras instancias. |
| 4. Fabric ampliado | Cumplido. Los 12 mods que desbloqueó la fila 9 están en la [matriz de compatibilidad](COMPATIBILITY.md) con su prueba, y también los de la fila 10. |

## Restricciones

- Cada servidor, cliente, JVM de referencia y compilación se ejecuta de uno en uno, dentro de `systemd-run` con `MemoryMax` y sin swap.
- Los JAR de mods Forge y NeoForge para 26.3 que falten se descargan solo con permiso del usuario. El corpus local tiene Clumps, Farmer's Delight y Create para 1.21.1, Collective 26.3 y Teleport Commands combinado. Las versiones 1.21.1 sirven para la referencia con Arclight, no para 26.3.
- El código portado de HotSpot es GPLv2. Cualquier otra pieza de la JDK se escribe aparte, como el `java.lang.Enum` del compilador.

## Riesgos

- La fase 9.8 (Mixins) y la 9.6 (tipos de Mojang) son las más largas. Si un tipo de Mojang no se puede compilar desde el JAR, pasa a ser un contrato del motor con su propia prueba diferencial.
- Las cifras de cobertura dependen del oráculo. Un `<clinit>` que necesita el `Bootstrap` del juego no se puede comparar fuera de un servidor, así que esos métodos se verifican con acciones de juego.
