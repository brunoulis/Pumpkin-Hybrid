/* Gson's `TypeToken` as the general frontend models it: see `com.google.gson.Gson`. */
package com.google.gson.reflect;

public class TypeToken<T> {
    protected TypeToken() {}

    /** shortcut: no reflection, so no type; the model's `fromJson` reads what the JSON holds. */
    public final java.lang.reflect.Type getType() {
        return null;
    }
}
