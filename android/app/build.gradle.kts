plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("com.mikepenz.aboutlibraries.plugin.android")
    id("androidx.baselineprofile")
}

val workspace: File = rootProject.projectDir.parentFile
val cargoVersion =
    providers
        .fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml"))
        .asText
        .get()
        .lineSequence()
        .first { it.startsWith("version = \"") }
        .substringAfter('"')
        .substringBefore('"')
val commitCount =
    providers.exec { commandLine("git", "rev-list", "--count", "HEAD") }.standardOutput.asText.get().trim().toInt()

fun abis(buildType: String?) =
    when (buildType) {
        "debug" -> listOf("x86_64")
        "release" -> listOf("arm64-v8a", "armeabi-v7a")
        else -> listOf("arm64-v8a", "armeabi-v7a", "x86_64")
    }

android {
    namespace = "xyz.spikers.plaivo"
    compileSdk { version = release(37) { minorApiLevel = 1 } }
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "xyz.spikers.plaivo"
        minSdk = 28
        targetSdk = 37
        versionCode = commitCount
        versionName = cargoVersion
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    lint { disable += "ChromeOsAbiSupport" }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

baselineProfile { dexLayoutOptimization = true }

androidComponents.finalizeDsl { android -> android.buildTypes.forEach { it.ndk.abiFilters += abis(it.name) } }

val ndkDir = androidComponents.sdkComponents.ndkDirectory

val rustSources =
    files(
        File(workspace, "Cargo.toml"),
        File(workspace, "Cargo.lock"),
        File(workspace, ".cargo/config.toml"),
        fileTree(File(workspace, "crates/core")),
        fileTree(File(workspace, "crates/ffi")),
        fileTree(File(workspace, "licenses")),
    )
val rustEnv = listOf("PLAIVO_TRAKT_ID", "PLAIVO_OAUTH_RELAY", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS")
val bindgenSources = files(File(workspace, "Cargo.lock"), fileTree(File(workspace, "crates/uniffi-bindgen")))

androidComponents.onVariants { variant ->
    val name = variant.name.replaceFirstChar { it.uppercase() }
    val profile = if (variant.buildType == "debug") "android-dev" else "android-release"
    val abis = abis(variant.buildType)
    val jniLibs = "build/rust/${variant.name}/jniLibs"
    val uniffi = "build/generated/uniffi/${variant.name}"
    variant.sources.java?.addStaticSourceDirectory(uniffi)
    variant.sources.jniLibs?.addStaticSourceDirectory(jniLibs)

    val buildRust = tasks.register<Exec>("buildRust$name") {
        description = "Builds the plaivo-ffi Rust library for Android ABIs with the $profile profile."
        workingDir = workspace
        inputs.files(rustSources).withPropertyName("sources").withPathSensitivity(PathSensitivity.RELATIVE)
        rustEnv.forEach { inputs.property(it, providers.environmentVariable(it).orElse("")) }
        val ndk = ndkDir.map { it.asFile.absolutePath }
        inputs.property("ndk", ndk)
        outputs.dir(jniLibs).withPropertyName("jniLibs")
        commandLine(
            listOf("cargo", "ndk") + abis.flatMap { listOf("-t", it) } +
                listOf("-P", variant.minSdk.apiLevel.toString(), "--link-libcxx-shared", "-o", file(jniLibs).absolutePath) +
                listOf("build", "-p", "plaivo-ffi", "--profile", profile),
        )
        doFirst { environment("ANDROID_NDK_HOME", ndk.get()) }
    }

    val generateBindings = tasks.register<Exec>("generateBindings$name") {
        description = "Generates Kotlin UniFFI bindings from the $profile Rust library."
        dependsOn(buildRust)
        workingDir = workspace
        val lib = file("$jniLibs/${abis.first()}/libplaivo_ffi.so")
        inputs.file(lib).withPropertyName("library").withPathSensitivity(PathSensitivity.NONE)
        inputs.file(File(workspace, "crates/ffi/uniffi.toml")).withPropertyName("config").withPathSensitivity(PathSensitivity.NONE)
        inputs.files(bindgenSources).withPropertyName("bindgen").withPathSensitivity(PathSensitivity.RELATIVE)
        outputs.dir(uniffi).withPropertyName("bindings")
        commandLine(
            "cargo", "run", "-q", "-p", "uniffi-bindgen", "--", "generate", "--library", lib.absolutePath,
            "--language", "kotlin", "--no-format", "--out-dir", file(uniffi).absolutePath,
        )
    }

    tasks.matching { it.name == "pre${name}Build" }.configureEach { dependsOn(generateBindings) }
}

val licenseConfig = layout.buildDirectory.dir("generated/aboutLibrariesConfig")
val licenseTexts = mapOf("Apache-2.0" to "Apache-2.0.txt", "LGPL-2.1-or-later" to "LGPL-2.1.txt")
val writeLicenseConfig = tasks.register("writeLicenseConfig") {
    description = "Writes AboutLibraries license texts for non-Maven dependencies."
    val sources = licenseTexts.mapValues { File(workspace, "licenses/${it.value}") }
    inputs.files(sources.values)
    val out = licenseConfig
    outputs.dir(out)
    doLast {
        val dir = out.get().dir("licenses").asFile.apply { mkdirs() }
        sources.forEach { (id, file) ->
            File(dir, "$id.json").writeText(groovy.json.JsonOutput.toJson(mapOf("name" to id, "hash" to id, "spdxId" to id, "content" to file.readText().replace("\r\n", "\n").trim())))
        }
    }
}
tasks.matching { it.name.startsWith("prepareLibraryDefinitions") }.configureEach { dependsOn(writeLicenseConfig) }

aboutLibraries {
    offlineMode = true
    collect { configPath = licenseConfig.get().asFile }
    export { excludeFields.addAll("description", "developers", "organization", "scm", "funding") }
}

androidComponents.onVariants { variant ->
    val name = variant.name.replaceFirstChar { it.uppercase() }
    val json = layout.buildDirectory.file("generated/aboutLibraries/${variant.name}/res/raw/aboutlibraries.json")
    val graph = configurations.named("${variant.name}RuntimeClasspath").flatMap { it.incoming.resolutionResult.rootComponent }
    val check = tasks.register("check${name}Licenses") {
        description = "Fails if any runtime dependency lacks license text."
        dependsOn("prepareLibraryDefinitions$name")
        inputs.file(json)
        doLast {
            val root = groovy.json.JsonSlurper().parse(json.get().asFile) as Map<*, *>
            val texts = root["licenses"] as Map<*, *>
            val libraries = (root["libraries"] as List<*>).map { it as Map<*, *> }
            val listed = libraries.map { it["uniqueId"] as String }.toSet()
            val problems = libraries.filter { lib ->
                val ids = lib["licenses"] as List<*>? ?: emptyList<Any>()
                ids.isEmpty() || ids.any { ((texts[it] as Map<*, *>?)?.get("content") as String?).isNullOrBlank() }
            }.map { "${it["uniqueId"]} has no license text" }.toMutableList()
            val modules = mutableSetOf<String>()
            fun walk(c: ResolvedComponentResult) {
                c.dependencies.filterIsInstance<ResolvedDependencyResult>().forEach { d ->
                    val id = d.selected.id
                    if ((id is ModuleComponentIdentifier) && modules.add("${id.group}:${id.module}")) walk(d.selected)
                }
            }
            walk(graph.get())
            problems += modules.filter { it !in listed && it.removeSuffix("-android").removeSuffix("-jvm") !in listed }.map { "$it is missing from the license list" }
            if (problems.isNotEmpty()) throw GradleException("Licenses:\n" + problems.joinToString("\n"))
            logger.lifecycle("${libraries.size} Maven libraries, ${modules.size} runtime modules, all licensed")
        }
    }
    tasks.matching { it.name == "assemble$name" }.configureEach { dependsOn(check) }
}

val libassAar = File(workspace, "deps/android/nuvio-libass.aar")
val fetchLibass = tasks.register<Exec>("fetchLibass") {
    description = "Downloads the pinned nuvio-libass AAR into deps/android."
    workingDir = workspace
    inputs.file(File(workspace, "xtask/src/main.rs")).withPropertyName("pin").withPathSensitivity(PathSensitivity.NONE)
    outputs.file(libassAar).withPropertyName("aar")
    commandLine("cargo", "run", "-q", "-p", "xtask", "--", "libass")
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.tv:tv-material:1.1.0")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime:2.11.1")
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-ui:1.11.1")
    implementation("androidx.media3:media3-ui-compose:1.11.1")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
    implementation(files(libassAar) { builtBy(fetchLibass) })
    implementation("io.coil-kt.coil3:coil-compose:3.7.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.7.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    baselineProfile(project(":baselineprofile"))
}
