// The Gson model against the Gson Minecraft ships (2.14.0): run it once against each and diff.
//   javac --release 25 -d <model> src/aot/jdk/com/google/gson/{,reflect/}*.java
//   javac -cp <gson.jar or model> -d <out> benchmarks/general_aot/models/GsonCheck.java
//   java -cp <out>:<gson.jar or model> GsonCheck
import com.google.gson.*;
import com.google.gson.reflect.TypeToken;
import java.io.*;
import java.util.*;

public class GsonCheck {
    public static void main(String[] args) throws Exception {
        Gson gson = new GsonBuilder().setPrettyPrinting().create();
        List<Map<String, Object>> maps = new ArrayList<>();
        maps.add(new HashMap<>());
        Map<String, Object> one = new HashMap<>(); one.put("minecraft:overworld", 512); maps.add(one);
        Map<String, Object> many = new HashMap<>();
        many.put("minecraft:the_nether", 256); many.put("a<b>&c='d'", -16); many.put("tab\tq\"\\", 0); many.put(" x\u0001", 7);
        maps.add(many);
        for (Map<String, Object> m : maps) {
            StringWriter w = new StringWriter();
            gson.toJson(m, w);
            System.out.println("OUT " + w.toString().replace("\n", "\\n"));
            Map<String, Integer> back = gson.fromJson(new StringReader(w.toString()), new TypeToken<Map<String, Integer>>() {}.getType());
            System.out.println("BACK " + new TreeMap<>(back));
        }
        Object empty = gson.fromJson(new StringReader("  \n"), new TypeToken<Map<String, Integer>>() {}.getType());
        System.out.println("EMPTY " + empty);
    }
}
