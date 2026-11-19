# Matriz de compatibilidad de Pumpkin Hybrid

El perfil Fabric verificado usa Minecraft Java 26.3, Fabric Loader 0.20.1 en el cliente y un host experimental Linux de Pumpkin. `run-content-aot` verifica los JAR originales admitidos y prepara los ELF automáticamente. Las pruebas con un cliente Fabric cubren las acciones de la tabla. Para cuatro mods y dos plugins en el mismo proceso se verificaron once módulos cargados, la recarga del mundo y la ausencia de JVM en el servidor. [Arranque reproducible](../../README.md#ensayo-nativo-con-tres-mods-y-un-plugin) · [Prueba vertical](AOT.md#teleport-commands-y-commandblocker-en-el-perfil-de-contenido)

| Extensión | Cobertura nativa verificada | Pendiente |
| --- | --- | --- |
| Clumps Fabric 26.3.2 | Fusión de orbes al generar XP y durante el tick, recogida y Mending. [Pruebas](AOT.md#mending-al-recoger-orbes-de-clumps) | Transformación general de Mixins de otros mods. |
| Clumps NeoForge 26.3.2 | Fusión, recogida de XP y recarga junto a CommandBlocker. [Pruebas](AOT.md#clumps-neoforge-con-plugins-bukkit) | API general de NeoForge y eventos para otros mods. |
| Random Items Command Forge 1.1 | `/getRandomItem` con permisos, límites, entrega de ítems y persistencia de inventario junto a CommandBlocker. [Pruebas](AOT.md#random-items-command-forge-con-plugins-bukkit) | API general de Forge y registros de contenido agregado por otros mods. |
| Farmer’s Delight Refabricated 3.6.30 | Olla, menú, arroz, sidra de manzana, experiencia, comparador y guardado. [Pruebas](AOT.md#sidra-de-manzana-de-farmers-delight) | El resto del contenido, el recetario y automatización del inventario. |
| Tech Reborn 6.2.1 | Generador de combustible, depósito de baja tensión, batería roja, cable de estaño y control de salida por redstone. [Pruebas](AOT.md#control-de-redstone-de-energía-de-tech-reborn) | Otras máquinas y cables, y el resto de los controles de RebornCore. |
| Every Mining Dimension Fabric 3.0.0 | Tres dimensiones planas, tres bloques de teletransporte y retorno persistente, verificados con un cliente Fabric 26.3. [Pruebas](AOT.md#bloques-de-teletransporte-minero) | Recetas, configuración de aparición de criaturas, decoración, velocidad al teletransportarse y entrypoint general. |
| No Surface Lava 1.2 | Descubrimiento automático del JAR Fabric y reemplazos de colocación para los lagos superficiales y manantiales de lava del Overworld. [Pruebas](AOT.md#reemplazo-de-generación-vanilla-desde-jars-fabric) | Otros modificadores de colocación, elementos de generación nuevos y recursos de bioma o ruido. |
| JAR Fabric de datos con dimensiones planas | Carga por descriptor, capas de bloques vanilla y sincronización de tipos con el cliente Java 26.3. [Pruebas](AOT.md#dimensiones-planas-desde-jars-fabric) | Generación por ruido, tipos compartidos, decoraciones, atributos y lógica de portales. |
| Teleport Commands 1.3.5 | `/worldspawn`, `/sethome` y `/home` con permisos y persistencia. [Pruebas](AOT.md#teleport-commands-y-commandblocker-en-el-perfil-de-contenido) | Cobertura del resto de comandos y APIs dinámicas. |
| Comandos Fabric | Descubrimiento por descriptor y bytecode, un argumento entero, permisos de nivel de Minecraft y colocación o consulta de un bloque vanilla. La consulta ejecuta una rama del callback según el bloque del mundo. [Pruebas](AOT.md#comandos-fabric-reconocidos-por-bytecode) | Árboles con varias ramas, predicados de permisos arbitrarios, operaciones sobre chunks descargados y consultas de propiedades del bloque. |
| HNoJoinMessage 1.0.0 y NoJoinLeaveMessages 1.0 | Callbacks de entrada y salida en dos plugins Bukkit de anuncios. [Pruebas](AOT.md#descubrimiento-de-plugins-bukkit-por-descriptor) | API general de Bukkit, dependencias entre plugins y puntos de entrada de Paper. |
| SimpleJoinMessages 1.0 | Avisos de entrada y salida con nombre y colores. [Pruebas](AOT.md#avisos-personalizados-con-simplejoinmessages) | Otros métodos de composición de texto y APIs dinámicas. |
| CommandBlocker 1.7.2 | Filtro de comandos con permiso de excepción, probado contra comandos del mod. [Pruebas](AOT.md#teleport-commands-y-commandblocker-en-el-perfil-de-contenido) | APIs de plugins más allá de su perfil fijado. |

La cobertura de Fabric y Bukkit es parcial. Los perfiles nativos de NeoForge y Forge cubren Clumps y Random Items Command, respectivamente. Arclight 1.21.1 con NeoForge sirve de referencia Java para Clumps, Farmer’s Delight, Create y LuckPerms. Paper y PatchBukkit sirven de referencia Java para el comportamiento de plugins. [Resultados de referencia](REFERENCE.md) · [Referencia PatchBukkit](NATIVE.md)

Nullscape 2.0.1 tiene una prueba reproducible en Fabric 26.3 sobre Java. El perfil nativo todavía necesita los ajustes de ruido y biomas del End. [Referencia de generación](REFERENCE.md#dimensiones-nuevas-y-generación-del-end-en-fabric-263)

El arranque de juego acepta subconjuntos de este perfil. La preparación de la demostración instala el conjunto completo. [Selección de extensiones](AOT.md#selección-de-extensiones-por-instancia)

El motor Pumpkin aporta sus APIs nativa y Wasm. La matriz del host híbrido registra resultados para las combinaciones que tienen una prueba publicada en este repositorio. La importación de mundos externos y la cobertura general del runtime Java siguen en la [hoja de ruta](ROADMAP.md).

La CI del workspace comprueba el formato, ejecuta Clippy, prepara los JAR fijados y verifica la compilación AOT y la caché. Las pruebas de juego con cliente Fabric y las mediciones se documentan con el escenario que se ejecutó. [Workflow](../../../.github/workflows/hybrid-compat.yml) · [Mediciones](PERFORMANCE.md)
