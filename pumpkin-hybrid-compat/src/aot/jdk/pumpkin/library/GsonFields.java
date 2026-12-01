/*
 * The fields of an object of the JAR that Gson binds, which the frontend's `gson_bindings`
 * writes into its class as `gson$fields`: names to boxed values, in Gson's order; with
 * `exposedOnly`, only the fields `@Expose` marks.
 */
package pumpkin.library;

import java.util.Map;

public interface GsonFields {
    Map<String, Object> gson$fields(boolean exposedOnly);
}
