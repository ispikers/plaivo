plugins {
    id("com.android.application") version "9.5.3" apply false
    id("com.android.test") version "9.5.3" apply false
    id("androidx.baselineprofile") version "1.5.0" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.5.0" apply false
    id("com.mikepenz.aboutlibraries.plugin.android") version "15.3.0" apply false
    id("com.diffplug.spotless") version "8.12.0"
}

spotless {
    java {
        target("*/src/**/*.java")
        palantirJavaFormat("2.96.0")
        removeUnusedImports()
    }
    kotlin {
        target("*/src/**/*.kt")
        ktfmt("0.64").kotlinlangStyle().configure { it.setMaxWidth(120) }
    }
}
