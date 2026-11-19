# Prueba funcional de la instancia de referencia

Ejecutada el 18 de noviembre de 2026 con Temurin Java 21.0.13+9. Un cliente real NeoForge 21.1.192 con los tres mods entró al mundo del perfil. La autenticación se desactivó temporalmente durante esa conexión de prueba en loopback. La configuración entregada vuelve a usar `online-mode=true`.

| Extensión | Resultado observado |
| --- | --- |
| Clumps 19.0.0.1 | Dos orbes de valores 3 y 7 pasaron a una entidad con `clumpedMap: {3: 1, 7: 1}`. El mapa sobrevivió a un reinicio. Al recoger el orbe, el jugador pasó de 0 XP a nivel 1 y 3 puntos de progreso, un total de 10 XP. |
| Farmer’s Delight 1.2.9 | La olla consumió arroz crudo y produjo `farmersdelight:cooked_rice` en la ranura 6. El resultado se conservó tras el reinicio. |
| Create 6.0.6 | El motor y el eje conectado registraron 16 RPM. Al romper el motor, el eje pasó a 0 RPM y volvió a 16 al reponerlo. El estado también se leyó a 16 RPM tras reiniciar. |
| LuckPerms Bukkit 5.5.71 | Un permiso de grupo persistió tras reiniciar y se heredó al asignar el grupo al jugador. Cambiar `bukkit.command.version` de falso a verdadero permitió ejecutar `/bukkit:version` con ese mismo jugador. |
| Protocolo Java | La consulta de estado devolvió el protocolo 767 y el cliente modificado completó la entrada al mundo. |

Con Farmer’s Delight 1.3.0 aparecieron errores de carga en dos recetas de integración con Create. El JAR empleaba el tipo `neoforge:tag` y Create 6.0.6 usa `fluid_tag` para ese serializador. La versión 1.2.9 usa el formato y la etiqueta de chocolate del Create fijado. El arranque de esa combinación completó sin los dos errores de recetas. La consulta externa de actualizaciones que hace `/bukkit:version` falló después de mostrar la versión local.

## Repetición en un mundo de prueba

Pega estos comandos en la consola de una instancia desechable. Tras unos segundos, comprueba el inventario de la olla, la velocidad y la fusión.

```text
forceload add 0 0
fill 0 119 0 10 119 5 minecraft:stone
setblock 2 120 0 minecraft:campfire
setblock 2 121 0 farmersdelight:cooking_pot{Inventory:{Size:8,Items:[{Slot:0,id:"farmersdelight:rice",count:1}]}}
setblock 5 120 0 create:creative_motor[facing=east]
setblock 6 120 0 create:shaft[axis=x]
summon minecraft:experience_orb 8.5 120.2 1.5 {Value:3s,Tags:["compat_orb"],NoGravity:1b}
summon minecraft:experience_orb 8.5 120.2 1.5 {Value:7s,Tags:["compat_orb"],NoGravity:1b}
lp creategroup compat-reference
lp group compat-reference permission set compat.smoke true
```

```text
data get block 2 121 0 Inventory
data get block 6 120 0 Speed
execute if entity @e[type=minecraft:experience_orb,tag=compat_orb]
data get entity @e[type=minecraft:experience_orb,tag=compat_orb,limit=1] clumpedMap
lp group compat-reference permission check compat.smoke
```

Ejecuta `save-all flush` y `stop`, arranca y repite las cinco consultas. Después, con un jugador conectado, compara `experience query <jugador> levels` y `experience query <jugador> points` antes y después de `tp <jugador> 8.5 120 1.5`. Prueba `/bukkit:version` desde el cliente con `lp user <jugador> permission set bukkit.command.version false` y de nuevo con `true`. Para comprobar la red de Create, quita el motor, mide la velocidad del eje y vuelve a poner el motor.

La prueba cubre estas operaciones de los JAR en Arclight. La [prueba del motor Pumpkin](ROADMAP.md) queda pendiente, igual que las contraptions móviles y el rendimiento bajo carga.

## Clumps en la referencia Fabric 26.3

Este perfil usa la misma versión de Minecraft que el servidor Pumpkin del piloto. La prueba arrancó Fabric Loader 0.20.1 con Temurin 25.0.5, Clumps 26.3.2 y Fabric API 0.166.2+26.3. El JAR de Clumps declara dos Mixins de `ExperienceOrb` y carece de un entrypoint de inicialización para el servidor. [Lanzador Fabric](https://meta.fabricmc.net/v2/versions/loader/26.3/0.20.1/1.1.2/server/jar) · [Clumps 26.3.2](https://modrinth.com/mod/clumps/version/J4I1wxJZ) · [Fabric API 0.166.2+26.3](https://modrinth.com/mod/fabric-api/version/Zns5SSRA)

| Archivo | SHA-256 |
| --- | --- |
| Lanzador Fabric 0.20.1, instalador 1.1.2 | `70446947655b4f8f286aba896aa4c19a255e8ca8a730636ef2a6017ae4415d95` |
| `Clumps-fabric-26.3-26.3.2.jar` | `8c72b1505a11ad93ed19b5a914eb6a036da92eb323d58da288bef36c19ed7624` |
| `fabric-api-0.166.2+26.3.jar` | `e8acacc7836f39237c83c2a664b039647ee36f93822797acc40cda44666002ea` |

En un mundo plano de prueba, coloca los dos mods en `mods/` y ejecuta el lanzador con `java -jar fabric-server.jar nogui`. Usa el perfil de Minecraft 26.3 para el cliente. Ejecuta en consola las siguientes órdenes y espera a que los orbes se fusionen.

```text
forceload add 8 1
fill 6 119 0 10 119 4 minecraft:stone
summon minecraft:experience_orb 8.5 120.2 1.5 {Value:3,Tags:["compat_orb"],NoGravity:1b}
summon minecraft:experience_orb 8.5 120.2 1.5 {Value:7,Tags:["compat_orb"],NoGravity:1b}
execute if entity @e[type=minecraft:experience_orb,tag=compat_orb]
data get entity @e[type=minecraft:experience_orb,tag=compat_orb,limit=1] clumpedMap
data get entity @e[type=minecraft:experience_orb,tag=compat_orb,limit=1] Value
```

La referencia devolvió un orbe, `clumpedMap: {3: 1, 7: 1}` y `Value: 10s`. Ejecuta `save-all flush` y `stop`. Al reiniciar, espera a que se cargue el chunk y repite las tres consultas. En la prueba, se recuperaron los mismos valores. Un cliente Minecraft 26.3 entró con cero experiencia y se teletransportó con `tp <jugador> 8.5 120.2 1.5`. Desapareció el orbe y `experience query` devolvió nivel 1 y 3 puntos.

### Fusión al generar experiencia en Fabric

El oráculo llama a `ExperienceOrb.award` en un chunk que ya admite ticks de entidades y consulta los resultados antes del tick siguiente. Clumps 26.3.2 busca en un cubo de lado 1, incorpora la porción al primer orbe vivo de la consulta y guarda en `Count` la cantidad anterior a la incorporación. La edad pasa a cero. [Oráculo Java](../../tests/fixtures/ClumpsAwardOracle.java)

| Entrega | Estado observado en Fabric 26.3 |
| --- | --- |
| 11 XP sin orbe cercano | Un orbe de 11, mapa `{1: 1, 3: 1, 7: 1}`, `Count: 2` |
| 7 XP junto a un orbe de 3 XP con edad 42 | Un orbe de 10, mapa `{3: 1, 7: 1}`, `Count: 1`, edad 0 |
| 1 XP con un orbe de 3 separado 0,875 bloques | Dos orbes con valores 1 y 3 |
| 0 XP | Cero orbes |

Compila la sonda con el classpath de Clumps y Fabric 26.3 de la prueba de reducción. Para ejecutar esta sonda, usa `compat.oracle.ClumpsAwardOracle` como entrypoint de servidor y un mundo nuevo. Las líneas `CLUMPS_AWARD` registran el mapa, el valor, la cantidad y la edad. [Preparación de la referencia](AOT.md#reducción-de-experiencia-de-clumps)

### Mending al recoger orbes de Clumps en Fabric

En Fabric 26.3 con Temurin 25.0.5, un cliente con inventario y XP reiniciados recogió orbes con las porciones indicadas. Cada pico de diamante tenía Mending 1. El valor de daño se comprobó en el NBT del inventario y en `equipment.offhand` para la segunda mano.

| Daño inicial | Porciones del orbe | Daño final | XP del jugador |
| --- | --- | --- | ---: |
| 1 | 1 | 0 | 1 |
| 3 | 1 y 1 | 0 | 1 |
| 9 | 3 | 3 | 0 |
| 1 en cada mano | 1 | 0 en las dos manos | 1 |

Para reproducir el caso de dos manos en un mundo de prueba, coloca al jugador en supervivencia sobre suelo sólido, reinicia sus niveles y puntos con `experience set`, y ejecuta estas órdenes para `Jugador`. Usa `7.5 150.05 5.5` como posición de prueba sobre suelo sólido y acerca al jugador al orbe para recogerlo.

```text
item replace entity Jugador weapon.mainhand with minecraft:diamond_pickaxe[minecraft:damage=1,minecraft:enchantments={"minecraft:mending":1}]
item replace entity Jugador weapon.offhand with minecraft:diamond_pickaxe[minecraft:damage=1,minecraft:enchantments={"minecraft:mending":1}]
summon minecraft:experience_orb 7.5 150.05 5.5 {Value:1s,clumpedMap:{"1":1}}
```

Invoca el orbe en la posición del jugador. Para comparar el resto de casos, ajusta el daño, deja vacía la mano secundaria y cambia `Value` y `clumpedMap` para que coincidan con las porciones.

### Contrato pendiente en Pumpkin

El bytecode del JAR aplica la fusión en `merge` y `tryMergeToExisting`, guarda y recupera `clumpedMap` mediante `ValueOutput` y `ValueInput`, y modifica la recogida y la reparación en `playerTouch`. `clumps$resolve` reduce cada par de valor y cantidad a un total con aritmética Java de 32 bits. Este método ofrece un primer caso diferencial AOT con entradas pequeñas y con desbordamiento.

En el checkout actual, `ExperienceOrbEntity` contiene una cantidad privada, guarda la salud y entrega experiencia y Mending dentro de su colisión. `EntitySpawnEvent` se publica antes de insertar la entidad y expone su ID, tipo, posición y mundo. La integración necesita puntos de extensión que permitan operar sobre orbes existentes, decidir su recogida y guardar y cargar los datos del mod desde el motor. El compilador y el adaptador seguirán dentro del workspace de compatibilidad. [Orbes de Pumpkin](../../../crates/pumpkin-core/src/entity/experience_orb.rs) · [Evento de aparición](../../../crates/pumpkin-core/src/plugin/api/events/entity/entity_spawn.rs)

La adaptación experimental aporta esos puntos de extensión para comprobar el comportamiento con dos orbes nuevos. La integración con la API upstream y la cobertura de los demás efectos del JAR siguen abiertas. [Fusión experimental en Pumpkin](AOT.md#fusión-experimental-de-orbes-nuevos-en-pumpkin)

Como control, el host Pumpkin 26.3 con el perfil de teletransporte instanció dos orbes etiquetados en un mismo punto. El selector contó dos entidades y las consultas de NBT devolvieron que `Value` y `clumpedMap` no existían. Este resultado fija el primer caso que deberá cambiar al activar Clumps.

También se revisó el `master` upstream en `eb4aa2fcf76661540b853ff554612fb63d45ed9f`. Mantiene Minecraft 26.3, la cantidad privada del orbe y el evento de aparición con ID y mundo. La actualización a esa revisión conserva los contratos pendientes de este caso. [Orbes en upstream](https://github.com/Pumpkin-MC/Pumpkin/blob/eb4aa2fcf76661540b853ff554612fb63d45ed9f/crates/pumpkin-core/src/entity/experience_orb.rs) · [Evento en upstream](https://github.com/Pumpkin-MC/Pumpkin/blob/eb4aa2fcf76661540b853ff554612fb63d45ed9f/crates/pumpkin-core/src/plugin/api/events/entity/entity_spawn.rs)

Farmer’s Delight Refabricated tiene un artefacto Fabric 26.3 que declara Fabric API y contiene la olla y las recetas. El corpus de referencia de 1.21.1 mantiene el Farmer’s Delight de NeoForge y Create 6.0.6. La consulta a Modrinth de Create y Create Fabric no devolvió una compilación para Fabric 26.3. [Farmer’s Delight Refabricated 26.3](https://modrinth.com/mod/farmers-delight-refabricated/version/dRScyUeE) · [Create](https://modrinth.com/mod/create) · [Create Fabric](https://modrinth.com/mod/create-fabric)

## Tres mods en una instancia Fabric 26.3

Con el mismo lanzador de Fabric, Clumps y Fabric API de la referencia anterior, se instalaron Farmer’s Delight Refabricated como caso intermedio y Tech Reborn como caso de maquinaria y energía. Tech Reborn incluye Reborn Core 6.2.1 y Team Reborn Energy 5.0.0 dentro de su JAR. [Farmer’s Delight Refabricated](https://modrinth.com/mod/farmers-delight-refabricated/version/dRScyUeE) · [Tech Reborn](https://modrinth.com/mod/techreborn/version/QexrQWIs)

| Archivo adicional | SHA-256 |
| --- | --- |
| `FarmersDelight-26.3-3.6.30+refabricated.jar` | `930dcbc51aa2435d4345955aee7b2bbb5bc43c94c8d0859da703c645e9587269` |
| `TechReborn-6.2.1.jar` | `e1ffdb206e3386f93c556d65254d344c0cec1f480ebdef876390e87501c20cbc` |

La olla sobre la hoguera cocinó un arroz y lo dejó en la ranura 6. El generador consumió carbón y registró `PowerAcceptor.energy: 1710L` durante la primera lectura. Tras guardar y reiniciar, conservó la producción y la lectura llegó a `2460L`. En ambos arranques la consola leyó un orbe de Clumps con `{3: 1, 7: 1}`. Las tres pruebas se ejecutaron en el mismo mundo de Fabric 26.3 con Java 25.

```text
forceload add 8 1
fill 6 119 0 14 119 4 minecraft:stone
setblock 7 120 1 minecraft:campfire
setblock 7 121 1 farmersdelight:cooking_pot{Inventory:{Items:[{Slot:0b,id:"farmersdelight:rice",count:1}]}}
setblock 11 120 1 techreborn:solid_fuel_generator
data merge block 11 120 1 {Items:{Items:[{Slot:0b,id:"minecraft:coal",count:1}]}}
summon minecraft:experience_orb 13.5 120.2 3.5 {Value:3s,Tags:["fabric263_test"],NoGravity:1b}
summon minecraft:experience_orb 13.5 120.2 3.5 {Value:7s,Tags:["fabric263_test"],NoGravity:1b}
```

Espera a que se complete la cocción. Consulta `data get block 7 121 1 Inventory` y `data get block 11 120 1 PowerAcceptor.energy`. Guarda, reinicia y comprueba que el arroz y la energía siguen presentes. Los resultados fijan las próximas pruebas del compilador y los registros de Pumpkin.

### Sidra de manzana en Fabric

En Fabric 26.3 con Farmer’s Delight Refabricated 3.6.30, un cliente en supervivencia insertó dos manzanas y una unidad de azúcar en tres ranuras de una olla caliente y colocó una botella de cristal en la ranura de recipientes. Recogió una sidra con límite de pila 16. Al beberla con la mano principal, el cliente recibió la botella vacía y observó Absorción I con 1199 ticks restantes en la primera lectura. El inicializador original fija 1200 ticks.

### Transiciones de cocción en un tick

En el mismo perfil Fabric, se congeló la simulación con `tick freeze` y se avanzó un tick por consulta. La olla estaba en `7 121 1`. Se prepararon los campos `CookTime`, `CookTimeTotal:100` e `Inventory` mediante `data merge block`. En los casos sin calor se colocó piedra debajo de la olla. En el caso de cocción se colocó una hoguera encendida.

| Entrada | Resultado después de `tick step 1` |
| --- | --- |
| Sin calor, `CookTime:9` | `CookTime:7` |
| Sin calor, `CookTime:1` | `CookTime:0` |
| Arroz crudo en la ranura 0, calor y `CookTime:98` | `CookTime:99`, el arroz sigue en la ranura 0 |
| Continuación del caso anterior | `CookTime:0`, la ranura 0 queda vacía y aparece arroz cocinado en la ranura 6 |
| Hoguera y carbón en la ranura 0, `CookTime:9` | `CookTime:7`, el carbón queda en la ranura 0 |
| Hoguera y carbón en la ranura 0, `CookTime:-3` | `CookTime:0` |
| Hoguera sin ingredientes, `CookTime:-3` | `CookTime:-3` |
| Sin calor, `CookTime:15, CookTimeTotal:5` | `CookTime:5, CookTimeTotal:5` |
| Hoguera y arroz, `CookTime:9, CookTimeTotal:20` | `CookTime:10, CookTimeTotal:100` |
| Hoguera y arroz, `CookTime:2147483647` | `CookTime:-2147483648`, sigue el arroz crudo |
| Hoguera y carbón, `CookTime:-2147483648` | `CookTime:100`, sigue el carbón |

Para la salida de la olla, se inició cada caso con una olla nueva sin calor. Se prepararon la comida en la ranura 6 y el cuenco en la ranura 7 mediante el NBT de inventario.

| Entrada | Inventario después de un tick |
| --- | --- |
| Olla vacía | Sigue vacía |
| Manzana en la ranura 6, sin recipiente requerido | Manzana en la ranura 8 |
| Arroz cocinado en la ranura 6, `Container` de tipo cuenco y ranura 7 vacía | Arroz en la ranura 6 |
| Mismo arroz, con un cuenco en la ranura 7 | Arroz en la ranura 8 y cuenco consumido |

El bytecode de `CookingPotBlockEntity.cookingTick` consulta calor, inventario y receta antes de llamar a `processCooking`. Las ramas de enfriamiento restan dos a `cookTime` y llaman a `Mth.clamp`. El prefijo de `processCooking` incrementa el progreso, lee la duración de la receta y compara el nuevo valor antes de consumir ingredientes. [Módulo AOT](AOT.md#decisiones-de-la-olla-de-farmers-delight)

En una segunda prueba, se colocó una olla sobre una hoguera con `CookTime:99`, dos arroces crudos en la ranura 0, dos cuencos en la ranura 7 y cuatro usos registrados de `farmersdelight:cooking/cooked_rice`. Tras un tick, volvió a `CookTime:0`, quedó un arroz crudo, quedó un cuenco, apareció un arroz cocinado en la ranura 8 y el contador pasó a cinco. El NBT conservó el cuenco requerido en `Container`. También se probó el estofado de champiñones con `CookTime:199` y dos setas de cada tipo en las ranuras 0 y 4. Un tick consumió una seta de cada tipo y un cuenco y dejó el estofado en la ranura 8. [Adaptador de inventario](AOT.md#recetas-e-inventario-de-la-olla)

## Registros y paleta de la olla

Una sonda de referencia ejecutada con Java 25 leyó `BuiltInRegistries` en `SERVER_STARTED`. Los 1.286 IDs de bloque, 1.658 de ítem y 49 de entidad de bloque de Fabric API sin mods de contenido coincidieron con los tres mapas de Pumpkin. Ambos contaban 35.723 estados de bloque.

| Entrada original | ID numérico con Farmer’s Delight Refabricated |
| --- | ---: |
| Bloque `farmersdelight:cooking_pot` | 1287 |
| Ítem `farmersdelight:cooking_pot` | 1659 |
| Entidad de bloque `farmersdelight:cooking_pot` | 50 |
| Menú `farmersdelight:cooking_pot` | 25 |
| Ítem `farmersdelight:rice` | 1754 |
| Ítem `farmersdelight:cooked_rice` | 1811 |

La olla tiene 24 estados, resultado de combinar `facing` (north, south, west, east), `support` (none, tray, handle) y `waterlogged` (true, false). El estado por defecto es north, none y false. Estos IDs también se observaron con los tres mods juntos. Su asignación depende de los registros de la instancia.

La sonda llamó a `RegistrySyncManager.createAndPopulateRegistryMap()` y verificó que `RegistrySyncPayload.CODEC` podía codificar y volver a leer el mapa y sus indicadores de registro opcional. Obtuvo 12 registros y 110.367 bytes de payload con Farmer’s Delight, y 13 registros y 133.674 bytes con los tres mods. El protocolo de Fabric anuncia `fabric:registry/sync` durante la configuración y espera `fabric:registry/sync/complete` después de que el cliente aplique el mapa. Esta medición ejercitó el códec original fuera de una conexión. [Fuentes del módulo de sincronización de Fabric API](https://maven.fabricmc.net/net/fabricmc/fabric-api/fabric-registry-sync-v0/8.0.5%2B1ca9f6365d/fabric-registry-sync-v0-8.0.5%2B1ca9f6365d-sources.jar)

En una copia aislada de Pumpkin #3887 en `32831d67a9861964784106e113485cc48854e8c7`, se registró el bloque con su ID textual y sus tres propiedades. La primera lectura del NBT convirtió `support=handle` en `support=none`. Tras corregir la lectura, el guardado de un chunk también perdió `support`. El parche conserva las propiedades del registro dinámico en ambas direcciones. La prueba guarda y vuelve a cargar una olla con asa, una olla en su estado por defecto y un bloque de piedra. Se puede repetir tras aplicar el parche a esa revisión con `cargo test --locked -p pumpkin-world --lib cooking_pot_palette_preserves_custom_support`. [Parche experimental](experiments/dynamic-block-chunk-properties.patch) · [Ensayo posterior de la entidad y el tick](AOT.md#tick-y-reinicio-en-un-mundo-de-pumpkin) · [Revisión probada](https://github.com/Pumpkin-MC/Pumpkin/pull/3887/commits/32831d67a9861964784106e113485cc48854e8c7)

### Conexión experimental de un cliente Fabric

Un cliente Minecraft 26.3 con Fabric Loader 0.20.1, Fabric API y Farmer’s Delight Refabricated entró en una instancia local del borrador de Pumpkin. La instancia anunció el canal de confirmación en `minecraft:register`, esperó a que el cliente anunciara `fabric:registry/sync`, envió el mapa en la fase de configuración y recibió `fabric:registry/sync/complete` antes de terminar la configuración.

La primera prueba de transporte ajustó los IDs de la olla y de tres ítems en el mapa de la referencia Java. En la segunda, el crate de compatibilidad codificó 48.944 bytes a partir de los registros de bloques e ítems de Pumpkin en el arranque. El cliente aplicó el mapa y una sonda leyó `farmersdelight:cooking_pot` en las dos posiciones del chunk, con `support=none` y `support=handle`. La consola de Pumpkin mostró el arroz cocinado en la ranura 8. Los mapas del proceso servidor incluían el ELF del mod y carecían de `libjvm`. La prueba cubre la sincronización del bloque y la cocción. Quedan el protocolo del menú y las interacciones del jugador. [Prueba de cocción y reinicio](AOT.md#tick-y-reinicio-en-un-mundo-de-pumpkin)

### Menú y recogida en la referencia Fabric

Un cliente Fabric 26.3 abrió la olla original con la mano vacía. El menú tenía 45 ranuras y mostraba un arroz cocinado en la ranura 8. El cliente pulsó esa ranura y obtuvo un arroz en el cursor. La consola del servidor Fabric pasó de mostrar un arroz en la salida a devolver `Inventory: {Items: []}`. El ensayo usó un arroz crudo y un cuenco sobre una hoguera, con `CookTime:99` y `CookTimeTotal:100`. [Sonda del cliente](../../tests/fixtures/cooking-pot-client/MenuProbe.java)

`ModMenuTypes` registra `farmersdelight:cooking_pot` como `ExtendedMenuType` con `BlockPos.STREAM_CODEC`. Fabric lo abre mediante el payload de juego `fabric-menu-api-v1:open_screen` con el identificador textual del menú, el ID de sesión en un byte, el título y la posición. El constructor del menú del cliente busca la entidad de bloque en esa posición. [Fuentes de Fabric Menu API](https://maven.fabricmc.net/net/fabricmc/fabric-api/fabric-menu-api-v1/2.0.31%2Bed66f0a35d/fabric-menu-api-v1-2.0.31%2Bed66f0a35d-sources.jar)

La misma sonda abrió el menú y recogió un arroz en el Pumpkin experimental. El servidor anunció también el registro de tipos de entidad de bloque, envió la entidad en el chunk y utilizó el protocolo de apertura de Fabric. La prueba comenzó con dos arroces crudos y dos cuencos. Después de cocinar y recoger la primera porción, la consulta del servidor y el NBT del chunk Anvil guardado al apagar solo contenían el arroz crudo y el cuenco restantes. [Ensayo del motor](AOT.md#tick-y-reinicio-en-un-mundo-de-pumpkin)

### Mayús + clic en la olla

En Fabric 26.3, con Farmer’s Delight Refabricated 26.3-3.6.30, la olla fría comenzó con 62 arroces crudos en la ranura 0, un arroz cocinado protegido en la 6, 62 cuencos en la 7 y dos arroces cocinados en la 8. Su NBT tenía `Container` con una botella de cristal para mantener la comida protegida sin servir durante el ensayo. El jugador empezó con tres arroces crudos y cuatro cuencos.

| Acción en el menú | Resultado observado |
| --- | --- |
| Mayús + clic en la salida 8 | Los dos arroces cocinados pasan a la ranura 44 del menú, que es la última de la barra rápida. |
| Mayús + clic en los tres arroces crudos del jugador | Dos completan la pila de 64 en la ranura 0. El otro pasa a la ranura 1. |
| Mayús + clic en los cuatro cuencos del jugador | Dos llenan la ranura 7 hasta 64 y los otros dos quedan en el jugador. Un segundo clic conserva ambos recuentos. |
| Mayús + clic en el arroz de la ranura 1 | El arroz vuelve a la ranura 9 del menú, la primera del inventario principal. |
| Mayús + clic en la comida protegida de la ranura 6 | La porción queda en la ranura 6. |

La consola confirmó el inventario de la olla `{0: arroz crudo ×64, 6: arroz cocinado ×1, 7: cuencos ×64}` y el del jugador `{1: cuencos ×2, 8: arroz cocinado ×2, 9: arroz crudo ×1}`. Los índices del jugador en NBT son los de su inventario y difieren de los del menú. [Ensayo en Pumpkin](AOT.md#mayús--clic-en-la-olla-de-farmers-delight)

### Experiencia de la olla en Fabric

En el mundo de referencia Fabric 26.3, se colocaron dos ollas frías con dos arroces cocinados en la ranura 8 de cada una. `RecipesUsed` registraba 20 usos de `farmersdelight:cooking/cooked_rice` y 3 de `farmersdelight:cooking/mushroom_stew` por olla. Las tasas del JAR son 0,35 y 1,0 respectivamente. El resultado acumulado fue de 10 puntos de experiencia por olla.

El primer clic derecho en la salida llevó el arroz al cursor y concedió los 10 puntos. Retirar el arroz restante de la misma olla conservó ese total. Mayús + clic en la salida de la segunda olla entregó los otros 10 puntos. El servidor confirmó ambos contadores vacíos, cuatro arroces en el inventario y nivel 2 con 4 puntos. [Ensayo nativo](AOT.md#experiencia-al-retirar-el-resultado-de-la-olla)

### Botín y componentes de la olla

En Fabric 26.3 con el JAR fijado de Farmer’s Delight, se preparó una olla fría con tres arroces crudos en la ranura 0, dos guisos de champiñones en la 6, cuatro botellas de cristal en la 7 y dos arroces servidos en la 8. El campo `Container` contenía un cuenco y `RecipesUsed` guardaba 20 usos de `farmersdelight:cooking/cooked_rice`.

Al romperla con un pico de diamante en supervivencia, el jugador recogió los ingredientes de la 0, las botellas de la 7 y el arroz servido de la 8. El ítem de olla llevó `farmersdelight:meal = {id: "minecraft:mushroom_stew", count: 2}` y `farmersdelight:container = {id: "minecraft:bowl", count: 1}`. Los orbes concedieron siete puntos de experiencia. Tras recolocarla con el cliente Fabric, el servidor confirmó los dos guisos en la ranura 6, el cuenco en `Container` y el contador `RecipesUsed` vacío. [Ensayo en Pumpkin](AOT.md#rotura-y-recolocación-de-la-olla)

Con dos porciones de arroz cocido en la ranura 6 y el campo `Container` ausente, `getContainer` obtuvo el cuenco del resultado. Fabric volvió a incluir ambos componentes en el ítem y restauró el cuenco y las dos porciones al recolocarlo.

### Señal de comparador de la olla

En Fabric 26.3, un comparador con `facing=north` al sur de la olla dio 1 con dos arroces cocidos en la ranura 6 y cuatro botellas en la 7. Se sustituyó el inventario por tres pilas de 64 arroces crudos en las ranuras 0 a 2 y la salida subió a 5. Con piedra entre la olla y el comparador, `OutputSignal` confirmó 0 con el inventario vacío y 5 al volver a cargar las tres pilas. Al retirarlas de una en una con Mayús + clic en el menú original, la señal pasó de 5 a 4, 2 y 0. El inventario del jugador recibió las tres pilas completas. [Ensayo nativo](AOT.md#señal-de-comparador-de-la-olla)

### Mayús + clic en el generador de Tech Reborn

En Fabric 26.3 con Tech Reborn y RebornCore 6.2.1, el generador tenía 63 carbones en la ranura 36 del menú y combustible ya encendido. El jugador tenía cuatro carbones, una zanahoria y una batería roja en las ranuras 27, 28 y 29 del menú. Los clics con Mayús en las ranuras 27, 28, 29, 37 y 36 completaron la pila de combustible, dejaron la zanahoria donde estaba, insertaron y retiraron la batería, y devolvieron los 64 carbones del generador. El inventario final del jugador contenía carbón ×64, zanahoria ×1, batería con carga positiva y carbón ×3 en los índices NBT 0, 1, 9 y 10. [Ensayo nativo](AOT.md#mayús--clic-en-el-generador-de-tech-reborn)

Para repetir la preparación en Fabric, coloca el generador sobre una plataforma y usa un jugador con inventario vacío. Después abre el menú y ejecuta la secuencia anterior.

```text
setblock 8 150 1 techreborn:solid_fuel_generator
data merge block 8 150 1 {BurnTime:60000,TotalBurnTime:60000,Items:{Items:[{Slot:0b,id:"minecraft:coal",count:63}]}}
give <jugador> minecraft:coal 4
give <jugador> minecraft:carrot 1
give <jugador> techreborn:red_cell_battery 1
```

### Control de redstone de energía de Tech Reborn

En Fabric 26.3, se preparó un generador encendido en `8 150 1` y un depósito de baja tensión orientado al este en `9 150 1`. Con el menú del generador abierto, el cliente usó el paquete `SetRedstoneStatePayload` para el elemento `power_io`. En `ENABLED_ON`, el depósito dejó de recibir energía hasta colocar un bloque de redstone en `8 150 0`. En `ENABLED_OFF`, el bloque de redstone detuvo la transferencia hasta retirarlo. Se leyeron el modo de la pantalla y el NBT del depósito para cada transición. [Ensayo nativo](AOT.md#control-de-redstone-de-energía-de-tech-reborn)

## Transiciones del generador de Tech Reborn

Se probaron tres generadores de combustible sólido sin máquinas conectadas en Fabric 26.3 con los tres JAR fijados. La configuración generada por Tech Reborn establece 10 unidades de energía por tick, un búfer de 10.000 y un máximo de transferencia de 32 por tick. Se congeló el mundo con `tick freeze`, se escribió el NBT inicial y se leyó el resultado después de cada `tick step 1`. [JAR y referencia del perfil](#tres-mods-en-una-instancia-fabric-263)

| Estado inicial | Tick 1 | Tick 2 | Tick 3 |
| --- | --- | --- | --- |
| Un carbón, sin energía ni combustión | Ranura vacía, `BurnTime:400`, `TotalBurnTime:400`, `energy:0L` | `BurnTime:399`, `energy:10L` | `BurnTime:398`, `energy:20L` |
| `BurnTime:2`, `TotalBurnTime:1600`, `energy:9995L` | Conserva los tres valores | Conserva los tres valores | Conserva los tres valores |
| Ranura vacía, sin energía ni combustión | Conserva los ceros | Conserva los ceros | Conserva los ceros |

El bytecode de `SolidFuelGeneratorBlockEntity.tick` llama primero a `PowerAcceptorBlockEntity.tick` de Reborn Core. Después comprueba el espacio para la producción de energía. Con combustible activo puede descontar un tick y producir energía. También puede consumir el siguiente combustible. Este contrato sirve para probar la traducción del generador aislado. La transferencia, los recipientes de combustible, la interfaz y la red de máquinas requieren casos propios.

En un segundo ensayo, un generador con un tick de combustión y 9.990 unidades produjo 10 y llegó a 10.000. Sin combustible de reserva puso ambos contadores a cero. Con otro carbón, lo consumió y restauró los contadores a 400 en el mismo tick. Un generador frío y lleno también consumió el primer carbón y quedó pausado en 400. El valor de combustión `-1` se conservó al probarlo con espacio y un carbón en la ranura. [Traducción AOT](AOT.md#generador-de-combustible-sólido)

Un cubo de lava produjo `BurnTime:5000` y dejó un cubo vacío al cargarse. En el siguiente tick bajó a 4.999 y añadió 10 unidades de energía. El generador con 9.995 unidades y dos ticks de combustible mantuvo ambos valores, pero cambió `active` de falso a verdadero porque quedaba espacio en el búfer.

### Carga de la batería roja de Tech Reborn

En Fabric 26.3 con Tech Reborn 6.2.1, la batería `techreborn:red_cell_battery` ocupa una sola unidad y admite 10.000 unidades de energía. La referencia guardó su carga como `team_reborn_energy:energy` de tipo NBT Long. Team Reborn Energy 5.0.0 envía ese componente como VarLong por red.

| Caso | Antes del tick (generador / batería) | Después del tick |
| --- | --- | --- |
| Batería vacía, 10 disponibles | 10 / 0 | 0 / 10 |
| Límite de transferencia | 80 / 0 | 48 / 32 |
| Cerca de la capacidad | 80 / 9.997 | 77 / 10.000 |
| Batería llena | 80 / 10.000 | 80 / 10.000 |
| Generador en combustión | 0 / 0 | 10 / 0 |
| Unidad vecina y batería | 44 / 0 | 0 / 12 |

En combustión, el siguiente tick deja 10 en el generador y 10 en la batería. En el último caso, la unidad vecina recibe 32 antes de la carga. El orden coincide con `SolidFuelGeneratorBlockEntity.tick`, que llama al tick del padre y a `discharge(1)` antes de producir energía. `SimpleItemEnergyStorageImpl.insert` limita la carga por la cantidad ofrecida, el espacio y la tasa de entrada. La sonda del cliente Fabric pudo retirar la batería cargada desde la ranura 37 y devolverla al inventario conservando ese componente.

### Transferencia a la unidad de baja tensión

Se compararon un generador pegado a `techreborn:low_voltage_su[facing=east]` y otro separado por un bloque de `techreborn:tin_cable`. Ambos empezaron con un carbón y sin energía. En el tick 2 la conexión directa dejó 10 unidades en el generador y cero en el depósito. Con cable, las 10 unidades ya estaban en el depósito. En el tick 6 la conexión directa tenía 10 en el generador y 40 en el depósito, mientras que con cable tenía cero y 50. El transporte directo y el transporte por cable necesitan pruebas de orden distintas al integrarse en Pumpkin.

Se verificaron también tres límites de la conexión directa, con el depósito situado al este del generador y sin combustible nuevo. Cada fila compara un solo tick en Fabric.

| Condición | Generador y depósito antes | Generador y depósito después |
| --- | --- | --- |
| El depósito admite solo 3 unidades más | 10 y 39.997 | 7 y 40.000 |
| La cara de salida del depósito apunta al generador | 10 y 0 | 10 y 0 |
| El generador dispone de 80 unidades transferibles | 80 y 0 | 48 y 32 |

La implementación de `PowerAcceptorBlockEntity.tick` recorre las seis caras antes de la producción del generador. `EnergyStorageUtil.move`, del JAR anidado Team Reborn Energy 5.0.0, primero simula la extracción y luego confirma la inserción y la extracción del mismo importe en una transacción. La unidad de baja tensión solo recibe energía por las caras distintas de su salida.

### Transporte por cable de estaño

Se congeló el mundo de Fabric 26.3 y se colocaron dos líneas de generador, cable y depósito dentro del mismo chunk. En cada fila, las cifras son la energía del generador, del cable y del depósito. Ambos generadores arrancaron con un carbón.

| Orden al colocar los bloques | Después de producir las primeras 10 unidades | Un tick después |
| --- | --- | --- |
| Generador antes que cable | 0, 0, 10 | 0, 0, 20 |
| Cable antes que generador | 10, 0, 0 | 10, 0, 10 |

Tras guardar y reiniciar, se restauró el combustible y se pusieron a cero los búferes con `data merge block`, conservando los bloques. En dos reinicios se invirtió qué línea entregó energía en el mismo tick. La línea de Z=1 retuvo las primeras 10 unidades en el generador y la de Z=3 las entregó al depósito. Para comprobar la recarga hay que medir el orden efectivo de los tickers de esa carga.

Se comprobaron otras topologías con el mismo perfil. Cada cable de estaño tiene capacidad de 128 y un límite de transferencia de 32 por destino. Los cables guardan su búfer en `energy` y usan el tipo de entidad `techreborn:cable`.

| Caso | Estado inicial | Después del primer despacho | Un tick después |
| --- | --- | --- | --- |
| Dos cables contiguos aislados | 33, 0 | 16, 17 | 16, 17 |
| Dos cables con exceso de energía en el NBT | 257, 0 | 128, 128 | 128, 128 |
| Cable con dos depósitos de entrada | 65, 39.997, 0 | 30, 40.000, 32 | 0, 40.000, 62 |
| Dos cables hacia un depósito de entrada | 41, 0, 0 | 4, 5, 32 | 0, 0, 41 |
| Cable contra la cara de salida del depósito | 41, 0 | 41, 0 | 41, 0 |

Para repetirlo, usa el perfil Fabric fijado y carga el chunk de las posiciones con `forceload add 1 1`. Ejecuta `tick freeze`, coloca la línea con el generador en `1 150 1`, el cable en `2 150 1` y el depósito en `3 150 1`. La segunda línea usa las mismas posiciones en Z=3 y coloca primero el cable. Carga el generador con `{Items:{Items:[{Slot:0b,id:"minecraft:coal",count:1}]}}` y el depósito con `[facing=east]`. Ejecuta `tick step 1` y consulta `data get block <posición> PowerAcceptor.energy` en generadores y depósitos, y `data get block <posición> energy` en los cables.

Para la rama coloca `techreborn:tin_cable{energy:65L}` en `1 150 9`, el depósito casi lleno en `2 150 9` con `[facing=east]{PowerAcceptor:{energy:39997L}}` y el depósito vacío en `1 150 10` con `[facing=south]`. Para el reparto entre dos cables, ponlos contiguos y usa `{energy:33L}` o `{energy:257L}` en el primero. Avanza los ticks con el mundo congelado y registra el primer despacho efectivo.

## Dimensiones nuevas y generación del End en Fabric 26.3

La prueba usa Minecraft 26.3, Fabric Loader 0.20.1, su lanzador 1.1.2, Fabric API 0.166.2+26.3 y Temurin 25.0.5+8. Descarga dos JAR publicados y comprueba el SHA-256. Cada escenario crea un mundo con semilla `20261119`. El control conserva Fabric API y la misma configuración de generación del Overworld. [Inventario de JAR](../../worldgen-artifacts.lock)

| JAR | Contrato observado |
| --- | --- |
| Every Mining Dimension Fabric 3.0.0 | Declara tres dimensiones de minería con generador plano y tipos de dimensión propios. El mod incluye un entrypoint Java y bloques de teletransporte. |
| Nullscape 2.0.1+26.3 | Sustituye la definición de `minecraft:the_end`, sus ajustes de ruido y su tipo de dimensión. El JAR incluye datos de generación y declara un descriptor Fabric sin entrypoints. |

Every Mining Dimension generó roca madre a Y=-64 y césped a Y=63 en su dimensión Overworld. En las dimensiones mineras Nether y End generó roca madre a Y=0 y, a Y=63, netherrack y piedra del End respectivamente. También se comprobó pizarra profunda a Y=-63 y piedra a Y=-2 en la primera. Cada dimensión conservó un bloque de oro colocado a Y=70 tras reiniciar. Las comprobaciones se hicieron desde la consola mediante `execute in`.

| Coordenadas X, Z del End | Superficie con Nullscape | Superficie del control |
| --- | ---: | ---: |
| 0, 0 | 51 | 68 |
| 1280, 0 | 172 | 0 |
| 1792, 256 | 0 | 0 |
| 2048, 1536 | 101 | 59 |

Se midió la primera posición libre sobre el terreno con `positioned over world_surface`. En `1280 171 0` la referencia con el mod tenía obsidiana y el control tenía aire. El cero es el resultado de la consulta de altura en una columna vacía.

```bash
python3 benchmarks/dimension_mods.py \
  --java /ruta/a/java25/bin/java \
  --fabric-template /ruta/a/instancia-fabric-26.3 \
  --work /ruta/nueva/a/dimension-mods
```

La plantilla aporta el lanzador y las bibliotecas de Fabric, `server.properties`, `eula.txt` y el JAR fijado de Fabric API en `mods/`. El banco crea sus propios mundos y deja los logs de los arranques en el directorio de trabajo.

En Pumpkin, `check-content-aot` identificó ambos mods pero rechazó sus JAR como extensiones fuera del perfil. Una copia del mundo generado por Fabric también se rechazó antes de abrirlo, porque el arranque normal exige un mundo del perfil híbrido. Los resultados de juego de esta sección corresponden a Fabric sobre Java. Quedan las transiciones de jugador y el comportamiento de los bloques de teletransporte.
