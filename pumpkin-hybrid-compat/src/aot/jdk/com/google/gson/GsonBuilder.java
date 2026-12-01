/* Gson's `GsonBuilder` as the general frontend models it: see `Gson`. */
package com.google.gson;

public final class GsonBuilder {
    private boolean pretty;
    private boolean escapeHtml = true;
    private boolean exposedOnly;

    public GsonBuilder() {}

    public GsonBuilder setPrettyPrinting() {
        pretty = true;
        return this;
    }

    public GsonBuilder disableHtmlEscaping() {
        escapeHtml = false;
        return this;
    }

    public GsonBuilder excludeFieldsWithoutExposeAnnotation() {
        exposedOnly = true;
        return this;
    }

    public Gson create() {
        return new Gson(pretty, escapeHtml, exposedOnly);
    }
}
