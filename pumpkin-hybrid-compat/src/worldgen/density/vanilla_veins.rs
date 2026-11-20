use serde_json::{Value, json};

const TOGGLE: &str = "minecraft:overworld/ore_vein/toggle";
const MASK: &str = "minecraft:overworld/ore_vein/mask";
const Y: &str = "minecraft:y";

pub(super) fn density(id: &str) -> Option<Value> {
    let path = id.strip_prefix("minecraft:overworld/ore_vein/")?;
    Some(match path {
        "copper_density" => vein_density(0, 50, json!(TOGGLE)),
        "iron_density" => vein_density(-60, -8, json!({"type":"negate", "input":TOGGLE})),
        "toggle" => {
            json!({"type":"cache", "input":vein_noise("minecraft:ore_veininess", 1.5, 0.0)})
        }
        "mask" => json!({"type":"cache", "input":range(json!(TOGGLE), -0.4, 0.4, json!(-1),
            json!({"type":"sub","left":0.08,"right":{
                "type":"max",
                "left":{"type":"abs","input":vein_noise("minecraft:ore_vein_a",4.0,1.0)},
                "right":{"type":"abs","input":vein_noise("minecraft:ore_vein_b",4.0,1.0)}
            }})
        )}),
        "richness" => json!({"type":"add",
            "left":{"type":"mul","left":{"type":"clamp","input":{"type":"abs","input":TOGGLE},
                "min":0.4,"max":0.6},"right":1.0},
            "right":-0.3
        }),
        "gap" => json!({"type":"sub","left":-0.3,"right":{
            "type":"noise","noise":"minecraft:ore_gap","xz_scale":1.0,"y_scale":1.0
        }}),
        _ => return None,
    })
}

fn range(input: Value, min: f32, max: f32, inside: Value, outside: Value) -> Value {
    json!({"type":"range_choice", "input":input, "min_inclusive":min, "max_exclusive":max,
        "when_in_range":inside, "when_out_of_range":outside})
}

fn vein_noise(noise: &str, scale: f32, outside: f32) -> Value {
    json!({"type":"interpolated","cell_size_xz":4,"cell_size_y":8,
        "input":range(json!(Y), -64.0, 57.0,
            json!({"type":"noise","noise":noise,"xz_scale":scale,"y_scale":scale}), json!(outside))
    })
}

fn vein_density(min_y: i32, max_y: i32, toggle: Value) -> Value {
    let gate = json!({"type":"add","left":{"type":"sub","left":toggle,"right":0.4},
        "right":{"type":"add","right":-0.2,"left":{"type":"mul","right":0.01,"left":{
            "type":"clamp","min":0.0,"max":20.0,"input":{"type":"min",
                "left":{"type":"sub","left":max_y,"right":Y},
                "right":{"type":"sub","left":Y,"right":min_y}}
        }}}
    });
    let density = range(gate, 0.0, 1_000_000.0, json!(0.7), json!(-1.0));
    let masked = range(json!(MASK), 0.0, 1_000_000.0, density, json!(-1.0));
    range(json!(Y), min_y as f32, max_y as f32, masked, json!(-1.0))
}
