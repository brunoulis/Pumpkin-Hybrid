# Pumpkin Hybrid Compat

These instructions cover this standalone Cargo workspace. Follow the parent Pumpkin repository's instructions when working elsewhere.

## Architecture

- Preserve the product target **JAR in → native code out → Pumpkin Rust engine**. Install from original mod and plugin JARs. Generate native modules automatically and validate their ABI before loading.
- Keep Pumpkin authoritative for worlds, players, ticks, entities, registries, and saves. Use the public plugin interfaces where they suffice. Keep the compiler, compatibility runtime, and loader adapters in this workspace. Version experimental engine hooks as patches for the pinned isolated checkout.
- Require one of Fabric, Forge, or NeoForge per modded instance. Document Bukkit, Spigot, and Paper support per API and profile. Keep Java runtime experiments and JVM-based behavioral baselines explicit in documentation and results.
- Treat class identity, Java initialization, object lifetimes, dispatch, exceptions, Java and Minecraft APIs, Mixins, reflection, and synchronization as compatibility contracts. Reject unsupported contracts with the profile, JAR or class, and relevant bytecode offset where available.
- Preserve synchronous mutation ordering in the server tick. Keep compilation and network or disk I/O away from the tick. Measure allocation, memory, CPU, tail latency, cold compilation and warm cache before claiming improvements.
- For modded content, verify persistent names and properties through a chunk round trip. Verify numeric registry IDs with the matching client before claiming gameplay compatibility. For modded item components, compare persistent names and values with the original JAR and verify inventory synchronization and reload.
- For the combined Fabric 26.3 profile, verify mod actions and Bukkit callbacks in one Pumpkin process. Repeat with the same saved world and a warm native cache, and report the behavior covered by each original JAR.

## Evidence and delivery

- Consult the existing Graphify index, check its commit, and verify findings in the actual source. Keep architecture proposals distinct from observed behavior.
- Pin original JARs, loader versions, mappings, executable tools and input hashes for each case. Compare the generated module against the original JVM behavior. Record which execution runtime each result used and include a without-JVM verification for native milestones.
- Treat the compatibility launcher, the Java reference profiles, the AOT prototype, and the native server as separate execution paths in evidence. Keep test worlds, downloaded binaries and generated machine code out of commits.
- Update the compatibility evidence and roadmap at each verified milestone. Prefer small commits confined to this workspace on `feature/compat-runtime` and push them to the configured fork when authorized.

## Understanding and porting mod and plugin JARs

Use two skills together: REA (`reverse-engineer-anything`) to understand a JAR, and `rust-anything` to prove that Rust code behaves like the Java it replaces.

- **REA first, always.** Before porting or rejecting a mod, open its JAR with REA: `inspect_managed_artifact` / `inspect_managed_members` for classes, fields, methods, entrypoints and Mixin targets; `decompile_*` / `batch_decompile` for bodies; `trace_feature` / `build_call_path` for the path from an entrypoint to the behavior; `compare_managed_members` between mod or Minecraft versions. Use the same tools on the vanilla `server-26.3.jar` and on host libraries (Fabric API, Architectury, Collective, MidnightLib). Record unresolved contracts with `record_unknown` and quote the class and bytecode offset in rejections. REA findings are observations, not proof: confirm them in a JVM baseline.
- **rust-anything for equivalence.** When a mod or vanilla unit is pure enough to port (noise, hashing, codecs, density functions, processors, loot or trade math, config parsing), `rust-anything bridge` it, `record` it on the real JVM with `CLASSPATH` set to the mod JAR plus `server-26.3.jar` and its bundled libraries, port it, then `diff`, `fuzz` and `gate`. Follow `languages/java.md` in the skill (int wrapping, `float` precision, UTF-16 strings, `HashMap` order, `Math.round`). Use `record --from-tests` when the mod ships tests, and `app record` / `app replay` for whole-server behavior.
- **Ship no JVM.** The rust-anything JNI bridge and wrapper classes are an oracle only. Move the gated `port.rs` logic into this workspace or the generated native module, keep the recorded cases as test fixtures when the license allows, and keep the without-JVM verification required above.
- **Feed the AOT.** When a ported unit generalizes (a bytecode pattern, a host-library API, a Mixin shape), add it to the JAR → native generator instead of a per-mod special case, so later mods and plugins compile without new hand work.
- **Environment.** Neither tool is on the default `PATH` with the project toolchain. Run them with `R=<Pumpkin-Hybrid-Compat>/.local; PATH=$R/cargo/bin:$R/java25/bin:$PATH CARGO_HOME=$R/cargo RUSTUP_HOME=$R/rustup`; `rust-anything doctor` must show `cargo`, `java` and `javac` ok. Keep rust-anything crates and recordings in `.local/`, out of commits, and run recordings under the memory cap like any server.

Read [vision](docs/hybrid/VISION.md), [architecture](docs/hybrid/ARCHITECTURE.md), [AOT experiment](docs/hybrid/AOT.md), and [roadmap](docs/hybrid/ROADMAP.md) before changing the native runtime direction.
