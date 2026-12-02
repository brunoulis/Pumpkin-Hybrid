# Plan de la fila 11

## Punto de partida (02-12-2026)

Los plugins Bukkit de la hoja de ruta se ejecutan hoy con perfiles hechos a mano: anuncios de entrada y salida (HNoJoinMessage, NoJoinLeaveMessages, SimpleJoinMessages), CommandBlocker y unos pocos más. El frontend general ya compila métodos de CommandWhitelist, Chunky y LuckPerms con la API de Paper como biblioteca y las interfaces del servidor ([Plugins Bukkit con la API de Paper](AOT.md#plugins-bukkit-con-la-api-de-paper)), pero esa tabla no está conectada a Pumpkin.

Las filas 9 y 10 dejaron el modelo que se reutiliza aquí: el JAR se compila entero con el frontend general, las clases de la plataforma son del servidor y el host las sirve sobre los objetos de Pumpkin, como hace con NeoForge, Forge y Collective.

## Especificación

La fila se cierra cuando se cumplen los cuatro criterios.

1. **Descriptor y carga.** `plugin.yml` (Bukkit y Spigot) y `paper-plugin.yml` (Paper): nombre, clase principal, versión, `api-version`, `depend`, `softdepend` y `loadbefore`. Los plugins se cargan en el orden de sus dependencias. Una dependencia que falta o una `api-version` posterior a la del servidor se rechazan con un mensaje que nombra el JAR.
2. **API de Bukkit sobre Pumpkin.** Ciclo de vida (`onLoad`, `onEnable`, `onDisable`), comandos de `plugin.yml` con su ejecutor, completado, alias, permiso y mensaje de permiso, permisos con sus valores por defecto (`op`, `true`, `false`, `not op`) e hijos, eventos con `registerEvents`, prioridad, `ignoreCancelled` y cancelación, persistencia (`getConfig`, `saveDefaultConfig`, `saveConfig`, `reloadConfig`, `YamlConfiguration` y la carpeta de datos) y el planificador síncrono.
3. **Plugins.** Al menos cinco plugins publicados, aparte de los pilotos, pasan sus acciones de juego igual que Paper 26.3 build 205. Entre ellos hay plugins de la API de Bukkit o Spigot y al menos uno de la de Paper (Adventure). Uno depende de otro plugin. Se prueban también junto a mods Fabric en la misma instancia.
4. **Tabla.** Los plugins se añaden a la [matriz de compatibilidad](COMPATIBILITY.md) con su prueba.

## Fases

| Fase | Contenido | Depende de |
| --- | --- | --- |
| 11.1 | Modo Bukkit del compilador: raíces desde `plugin.yml`, clases de la plataforma del servidor, `@EventHandler` y ejecutores exportados. | Fila 9 |
| 11.2 | Descriptor, orden de carga y validación en el lanzador; módulo de plugins en el host. | 11.1 |
| 11.3 | Runtime de la API: ciclo de vida, comandos, permisos, eventos, configuración YAML y planificador. | 11.2 |
| 11.4 | Plugins publicados con referencia Paper 26.3 y cliente, uno con dependencia, y convivencia con mods. | 11.3 |

## Estado de la fila 11 (02-12-2026)

| Fase | Estado |
| --- | --- |
| 11.1 | Hecha: `Fml::Bukkit` en el compilador ([plugins compilados enteros](AOT.md#plugins-bukkit-compilados-enteros)). |
| 11.2 | Hecha: descriptor, orden y rechazos en el lanzador (`--bukkit-code`), y un módulo propio de plugins en el host, con un `Runtime` por módulo. |
| 11.3 | Hecha: ciclo de vida, comandos, permisos, eventos, configuración YAML, planificadores de Bukkit, Paper y Folia, y Adventure. |
| 11.4 | Hecha: seis plugins publicados frente a Paper 26.3 build 205 con un cliente. |

### Criterios de la fila 11

| Criterio | Estado |
| --- | --- |
| 1. Descriptor y carga | Cumplido. `plugin.yml` y `paper-plugin.yml`, orden por `depend`, `softdepend` y `loadbefore`, dependencia que falta y `api-version` posterior rechazadas nombrando el JAR (prueba `code_plugins_are_ordered_and_a_missing_dependency_names_its_jar`). |
| 2. API de Bukkit sobre Pumpkin | Cumplido. Las pruebas comparan el ciclo de vida, los comandos con permiso, uso y mensaje de permiso, los permisos con sus valores por defecto, los eventos de entrada, chat y su cancelación, la configuración YAML con su persistencia y el planificador. El completado (`onTabComplete`), los alias, los hijos de permisos, la prioridad entre plugins e `ignoreCancelled` están implementados, pero ningún plugin de la prueba los ejercita. |
| 3. Plugins | Cumplido. BetterWarps, simplespawn, JoinMessage, SimpleWarps (Bukkit y Spigot), TPSpawn (Paper, con Adventure) y Missing Colors, que depende de PuddingAPI. Todos dan los mismos valores que Paper. También funcionan junto a mods Fabric de código en la misma instancia. |
| 4. Tabla | Cumplido: [matriz de compatibilidad](COMPATIBILITY.md). |

Fuera de la fila: los letreros y el yunque de Missing Colors, SetHome (títulos de Adventure, `Duration`), DeathBan (listas de baneos, `Date`), SimpleBack y DisableJoinMessage. Tampoco se ejecuta la red de los plugins (comprobación de actualizaciones, bStats) ni el trabajo en hilos propios.

## Corpus inicial

Descargados de Modrinth y comprobados con su sha512, en `.local/claude-row11/plugins` (fuera del repositorio):

| Plugin | API | Qué prueba |
| --- | --- | --- |
| BetterWarps 3.1 | Bukkit | Comandos con permiso y mensaje, `config.yml` y `warps.yml`, teletransporte. |
| simplespawn 1.3 | Bukkit 1.13 | Comandos, configuración, evento de entrada. |
| SimpleWarps 1.1 | Bukkit | Comandos y persistencia. |
| DeathBan 1.3.1 | Bukkit 1.13 | Muerte, permiso de inmunidad, planificador, configuración. |
| JoinMessage 1.0 | Paper 1.20 | Entrada y salida con `messages.yml`, `softdepend` de PlaceholderAPI. |
| Missing Colors 3.1.1 y PuddingAPI | Paper, Spigot | `depend` de PuddingAPI, colores en el chat. |
| SetHome 6.3 | Paper 26.2 | Adventure, completado, traducciones y persistencia. |
| SimpleBack 1.0.2 | Paper 1.20 | Varios eventos, permisos con hijos, retraso y enfriamiento. |
| TPSpawn 1.3.0 | Paper | Comando con enfriamiento. |
| DisableJoinMessage 1.2 | Bukkit 1.13 | Eventos y bStats. |
