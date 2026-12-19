-keep class com.sun.jna.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
# JNA reflects on UniFFI's Structures (fields by @FieldOrder name, constructors) and Callback methods
-keep class * extends com.sun.jna.Structure { <fields>; <init>(...); }
-keep interface * extends com.sun.jna.Callback { <methods>; }
# read through reflection by nuvio-libass's AssMatroskaExtractor
-keepclassmembers class androidx.media3.extractor.mkv.MatroskaExtractor {
    androidx.media3.extractor.ExtractorOutput extractorOutput;
    androidx.media3.common.util.ParsableByteArray subtitleSample;
}
