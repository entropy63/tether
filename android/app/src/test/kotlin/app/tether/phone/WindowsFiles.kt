package app.tether.phone

import android.util.AtomicFile
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.annotation.RealObject
import org.robolectric.shadow.api.Shadow
import org.robolectric.util.ReflectionHelpers.ClassParameter
import org.robolectric.util.ReflectionHelpers.ClassParameter.from
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

// Android's own code expects the file system of a phone. These give it that where the
// tests run on Windows; elsewhere they hand everything on as it is.

/**
 * On a phone a rename replaces the file that is there. On Windows it fails. This also tells [step] before and
 * after each change, for a test that looks at what an app leaves that ends there.
 */
@Implements(AtomicFile::class)
class ReplacingAtomicFile {
    @RealObject private lateinit var real: AtomicFile

    private fun <T> change(what: String, vararg with: ClassParameter<*>): T {
        step()
        return try {
            Shadow.directlyOn<T, AtomicFile>(real, AtomicFile::class.java, what, *with)
        } catch (e: RuntimeException) {
            // As it was before it went through here.
            throw e.cause as? IOException ?: e
        }.also { step() }
    }

    @Implementation
    fun startWrite(): FileOutputStream = change("startWrite")

    @Implementation
    fun finishWrite(out: FileOutputStream?): Unit = change("finishWrite", from(FileOutputStream::class.java, out))

    @Implementation
    fun delete(): Unit = change("delete")

    companion object {
        @Volatile var step: () -> Unit = {}

        @JvmStatic
        @Implementation
        fun rename(source: File, target: File) {
            if (File.separatorChar == '\\' && source.isFile) target.delete()
            Shadow.directlyOn<Unit, AtomicFile>(
                AtomicFile::class.java,
                "rename",
                from(File::class.java, source),
                from(File::class.java, target),
            )
        }
    }
}

/** The check that a file is inside a shared folder, which looks for `/` in the paths. */
@Implements(className = SHARED_FOLDERS, isInAndroidSdk = false)
class SlashedSharedFolders {
    @RealObject private lateinit var real: Any

    @Implementation
    fun belongsToRoot(file: String, root: String): Boolean = Shadow.directlyOn(
        real,
        SHARED_FOLDERS,
        "belongsToRoot",
        from(String::class.java, File(file).invariantSeparatorsPath),
        from(String::class.java, File(root).invariantSeparatorsPath),
    )
}

private const val SHARED_FOLDERS = "androidx.core.content.FileProvider\$SimplePathStrategy"
