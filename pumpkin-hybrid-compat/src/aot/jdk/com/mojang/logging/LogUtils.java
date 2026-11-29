/* Mojang's `LogUtils.getLogger` over the frontend's `Logger`; built with `org/slf4j/Logger.java`. */
package com.mojang.logging;

import org.slf4j.Logger;

public final class LogUtils {
    private static final Logger LOGGER = new Dropped();

    private LogUtils() {}

    public static Logger getLogger() {
        return LOGGER;
    }

    private static final class Dropped implements Logger {}
}
