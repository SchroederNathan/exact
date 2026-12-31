// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.
package exact.app

internal object Abi {
    const val VERSION = 1
    const val SESSION = 0L
    const val WASM_LIMIT_RECORDS = 4096
    const val WASM_LIMIT_BYTES = 16777216
    const val WASM_LIMIT_KEPT = 268435456

    const val EXPORT_SOURCE = 1
    const val EXPORT_FUNCTION = 2

    const val EVENT_OPENED = 1
    const val EVENT_CALL = 2
    const val EVENT_DROPPED = 3
    const val EVENT_REPLY = 4
    const val EVENT_REPLY_FAILED = 5
    const val EVENT_KEPT = 6
    const val EVENT_CLOCK = 20
    const val EVENT_TIMER_FIRED = 21
    const val EVENT_LIFE = 22
    const val EVENT_LIFE_TASK_RESULT = 23
    const val EVENT_SECRET_RESULT = 24
    const val EVENT_FILE_RESULT = 25
    const val EVENT_FILE_CHANGED = 26
    const val EVENT_BG_RESULT = 27
    const val EVENT_PACKAGE_RESULT = 60
    const val EVENT_PACKAGE_EVENT = 61
    const val EVENT_PLATFORM_MAIN_RESULT = 62
    const val EVENT_STREAM_DEMAND = 63
    const val EVENT_HTTP_HEAD = 30
    const val EVENT_HTTP_CHUNK = 31
    const val EVENT_HTTP_BODY_WANT = 32
    const val EVENT_HTTP_FAILED = 33
    const val EVENT_HTTP_FILE_DONE = 34
    const val EVENT_TRANSFER_RESULT = 35
    const val EVENT_TRANSFER_EVENT = 36
    const val EVENT_HTTP_PROGRESS = 37
    const val EVENT_WS_OPENED = 40
    const val EVENT_WS_MESSAGE = 41
    const val EVENT_WS_SENT = 42
    const val EVENT_WS_CLOSED = 43
    const val EVENT_WS_FAILED = 44

    const val WORK_ANSWER = 1
    const val WORK_FAIL = 2
    const val WORK_SEND = 3
    const val WORK_KEEP = 4
    const val WORK_RELEASE = 5
    const val WORK_AGAIN = 6
    const val WORK_REOPEN = 7
    const val WORK_ANSWER_VIEW = 8
    const val WORK_ANSWER_HANDLE = 9
    const val WORK_TIMER_SET = 20
    const val WORK_TIMER_CLEAR = 21
    const val WORK_LIFE_BEGIN_TASK = 22
    const val WORK_LIFE_END_TASK = 23
    const val WORK_SECRET = 24
    const val WORK_FILE = 25
    const val WORK_BG = 27
    const val WORK_PACKAGE_CALL = 60
    const val WORK_PACKAGE_SUBSCRIBE = 61
    const val WORK_PACKAGE_UNSUBSCRIBE = 62
    const val WORK_PLATFORM_MAIN = 63
    const val WORK_STREAM_OPEN = 64
    const val WORK_STREAM_EMIT = 65
    const val WORK_STREAM_EMIT_VIEW = 66
    const val WORK_STREAM_EMIT_HANDLE = 67
    const val WORK_STREAM_END = 68
    const val WORK_REFRESH = 69
    const val WORK_HTTP_OPEN = 30
    const val WORK_HTTP_READ = 31
    const val WORK_HTTP_BODY_CHUNK = 32
    const val WORK_HTTP_CANCEL = 33
    const val WORK_TRANSFER = 34
    const val WORK_WS_CONNECT = 40
    const val WORK_WS_SEND = 41
    const val WORK_WS_READ = 42
    const val WORK_WS_CLOSE = 43

    const val TAG_NUMBER = 0
    const val TAG_BOOL = 1
    const val TAG_TEXT = 2
    const val TAG_UNIT = 3
    const val TAG_NONE = 4
    const val TAG_SOME = 5
    const val TAG_LIST = 6
    const val TAG_RECORD = 7

    const val LIFE_FOREGROUND = 1
    const val LIFE_BACKGROUND = 2
    const val LIFE_MEMORY_WARNING = 3
    const val LIFE_TASK_EXPIRING = 4

    const val SECRET_READ = 1
    const val SECRET_WRITE = 2
    const val SECRET_DELETE = 3
    const val SECRET_KEY_MAKE = 4
    const val SECRET_KEY_PUBLIC = 5
    const val SECRET_KEY_SIGN = 6
    const val SECRET_KEY_DECRYPT = 7
    const val SECRET_KEY_AGREE = 8
    const val SECRET_KEY_DELETE = 9

    const val SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY = 0
    const val SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK = 1
    const val SECRET_ACCESSIBLE_WHEN_UNLOCKED_THIS_DEVICE_ONLY = 2
    const val SECRET_ACCESSIBLE_WHEN_UNLOCKED = 3
    const val SECRET_ACCESSIBLE_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY = 4

    const val SECRET_UNLOCK_NONE = 0
    const val SECRET_UNLOCK_USER_PRESENCE = 1
    const val SECRET_UNLOCK_BIOMETRY_ANY = 2
    const val SECRET_UNLOCK_BIOMETRY_CURRENT_SET = 3
    const val SECRET_UNLOCK_DEVICE_PASSCODE = 4

    const val FILE_DIRS = 1
    const val FILE_ASSET = 2
    const val FILE_PICK = 3
    const val FILE_OPEN_PICKED = 4
    const val FILE_CLOSE_PICKED = 5
    const val FILE_WATCH_START = 6
    const val FILE_WATCH_STOP = 7
    const val FILE_PRIVATE_READ = 8
    const val FILE_PRIVATE_WRITE = 9
    const val FILE_PRIVATE_REMOVE = 10
    const val FILE_PRIVATE_LIST = 11

    const val FILE_CHANGE_CREATED = 1
    const val FILE_CHANGE_MODIFIED = 2
    const val FILE_CHANGE_REMOVED = 3
    const val FILE_CHANGE_RENAMED = 4
    const val FILE_CHANGE_RESCAN = 5

    const val BG_AVAILABILITY = 1
    const val BG_REGISTER = 2
    const val BG_REQUEST = 3
    const val BG_UNREGISTER = 4

    const val PKG_EVENT_ITEM = 1
    const val PKG_EVENT_END = 2
    const val PKG_EVENT_ERROR = 3

    const val PLATFORM_HOSTLESS = 0
    const val PLATFORM_IOS = 1
    const val PLATFORM_MACOS = 2
    const val PLATFORM_ANDROID = 3
    const val PLATFORM_WINDOWS = 4
    const val PLATFORM_LINUX = 5
    const val PLATFORM_WEB = 6
    const val PLATFORM_WATCHOS = 7

    const val STREAM_LATEST = 1
    const val STREAM_EVERY = 2

    const val HTTP_BODY_NONE = 0
    const val HTTP_BODY_BYTES = 1
    const val HTTP_BODY_STREAM = 2
    const val HTTP_BODY_FILE = 3

    const val HTTP_RESPONSE_STREAM = 0
    const val HTTP_RESPONSE_FILE = 1

    const val TRANSFER_START_DOWNLOAD = 1
    const val TRANSFER_START_UPLOAD = 2
    const val TRANSFER_LIST = 3
    const val TRANSFER_CANCEL = 4
    const val TRANSFER_STATUS = 5
    const val TRANSFER_FORGET = 6

    const val NET_ERR_OTHER = 0
    const val NET_ERR_TIMEOUT = 1
    const val NET_ERR_NO_CONNECTION = 2
    const val NET_ERR_NAME_NOT_FOUND = 3
    const val NET_ERR_TLS = 4
    const val NET_ERR_REFUSED_BY_GRANT = 5
    const val NET_ERR_CANCELLED = 6
    const val NET_ERR_HTTP_STATUS = 7
    const val NET_ERR_INVALID_INPUT = 8
    const val NET_ERR_PROTOCOL = 9

    const val TRANSFER_EVENT_PROGRESS = 1
    const val TRANSFER_EVENT_COMPLETED = 2
    const val TRANSFER_EVENT_FAILED = 3
    const val TRANSFER_EVENT_CANCELLED = 4

    const val WS_TEXT = 1
    const val WS_BINARY = 2
    const val WS_PING = 3
    const val WS_PONG = 4
}
