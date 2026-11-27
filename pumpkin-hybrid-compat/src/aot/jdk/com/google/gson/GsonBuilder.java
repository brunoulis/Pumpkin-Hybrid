/* Gson's `GsonBuilder` as the general frontend models it: see `Gson`. */
package com.google.gson;

public final class GsonBuilder {
    private boolean pretty;

    public GsonBuilder() {}

    public GsonBuilder setPrettyPrinting() {
        pretty = true;
        return this;
    }

    public Gson create() {
        return new Gson(pretty);
    }
}
