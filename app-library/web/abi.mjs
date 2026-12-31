// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.
export const VERSION = 1;
export const SESSION = 0;
export const LIMIT_RECORDS = 4096;
export const LIMIT_BYTES = 16777216;
export const LIMIT_KEPT = 268435456;

export const EXPORT_SOURCE = 1;
export const EXPORT_FUNCTION = 2;

export const EVENT_OPENED = 1;
export const EVENT_CALL = 2;
export const EVENT_DROPPED = 3;
export const EVENT_REPLY = 4;
export const EVENT_REPLY_FAILED = 5;
export const EVENT_KEPT = 6;
export const EVENT_CLOCK = 20;
export const EVENT_TIMER_FIRED = 21;
export const EVENT_LIFE = 22;
export const EVENT_LIFE_TASK_RESULT = 23;
export const EVENT_SECRET_RESULT = 24;
export const EVENT_FILE_RESULT = 25;
export const EVENT_FILE_CHANGED = 26;
export const EVENT_BG_RESULT = 27;
export const EVENT_PACKAGE_RESULT = 60;
export const EVENT_PACKAGE_EVENT = 61;
export const EVENT_PLATFORM_MAIN_RESULT = 62;
export const EVENT_STREAM_DEMAND = 63;
export const EVENT_HTTP_HEAD = 30;
export const EVENT_HTTP_CHUNK = 31;
export const EVENT_HTTP_BODY_WANT = 32;
export const EVENT_HTTP_FAILED = 33;
export const EVENT_HTTP_FILE_DONE = 34;
export const EVENT_TRANSFER_RESULT = 35;
export const EVENT_TRANSFER_EVENT = 36;
export const EVENT_HTTP_PROGRESS = 37;
export const EVENT_WS_OPENED = 40;
export const EVENT_WS_MESSAGE = 41;
export const EVENT_WS_SENT = 42;
export const EVENT_WS_CLOSED = 43;
export const EVENT_WS_FAILED = 44;

export const WORK_ANSWER = 1;
export const WORK_FAIL = 2;
export const WORK_SEND = 3;
export const WORK_KEEP = 4;
export const WORK_RELEASE = 5;
export const WORK_AGAIN = 6;
export const WORK_REOPEN = 7;
export const WORK_ANSWER_VIEW = 8;
export const WORK_ANSWER_HANDLE = 9;
export const WORK_TIMER_SET = 20;
export const WORK_TIMER_CLEAR = 21;
export const WORK_LIFE_BEGIN_TASK = 22;
export const WORK_LIFE_END_TASK = 23;
export const WORK_SECRET = 24;
export const WORK_FILE = 25;
export const WORK_BG = 27;
export const WORK_PACKAGE_CALL = 60;
export const WORK_PACKAGE_SUBSCRIBE = 61;
export const WORK_PACKAGE_UNSUBSCRIBE = 62;
export const WORK_PLATFORM_MAIN = 63;
export const WORK_STREAM_OPEN = 64;
export const WORK_STREAM_EMIT = 65;
export const WORK_STREAM_EMIT_VIEW = 66;
export const WORK_STREAM_EMIT_HANDLE = 67;
export const WORK_STREAM_END = 68;
export const WORK_REFRESH = 69;
export const WORK_HTTP_OPEN = 30;
export const WORK_HTTP_READ = 31;
export const WORK_HTTP_BODY_CHUNK = 32;
export const WORK_HTTP_CANCEL = 33;
export const WORK_TRANSFER = 34;
export const WORK_WS_CONNECT = 40;
export const WORK_WS_SEND = 41;
export const WORK_WS_READ = 42;
export const WORK_WS_CLOSE = 43;

export const TAG_NUMBER = 0;
export const TAG_BOOL = 1;
export const TAG_TEXT = 2;
export const TAG_UNIT = 3;
export const TAG_NONE = 4;
export const TAG_SOME = 5;
export const TAG_LIST = 6;
export const TAG_RECORD = 7;

export const LIFE_FOREGROUND = 1;
export const LIFE_BACKGROUND = 2;
export const LIFE_MEMORY_WARNING = 3;
export const LIFE_TASK_EXPIRING = 4;

export const SECRET_READ = 1;
export const SECRET_WRITE = 2;
export const SECRET_DELETE = 3;
export const SECRET_KEY_MAKE = 4;
export const SECRET_KEY_PUBLIC = 5;
export const SECRET_KEY_SIGN = 6;
export const SECRET_KEY_DECRYPT = 7;
export const SECRET_KEY_AGREE = 8;
export const SECRET_KEY_DELETE = 9;

export const SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY = 0;
export const SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK = 1;
export const SECRET_ACCESSIBLE_WHEN_UNLOCKED_THIS_DEVICE_ONLY = 2;
export const SECRET_ACCESSIBLE_WHEN_UNLOCKED = 3;
export const SECRET_ACCESSIBLE_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY = 4;

export const SECRET_UNLOCK_NONE = 0;
export const SECRET_UNLOCK_USER_PRESENCE = 1;
export const SECRET_UNLOCK_BIOMETRY_ANY = 2;
export const SECRET_UNLOCK_BIOMETRY_CURRENT_SET = 3;
export const SECRET_UNLOCK_DEVICE_PASSCODE = 4;

export const FILE_DIRS = 1;
export const FILE_ASSET = 2;
export const FILE_PICK = 3;
export const FILE_OPEN_PICKED = 4;
export const FILE_CLOSE_PICKED = 5;
export const FILE_WATCH_START = 6;
export const FILE_WATCH_STOP = 7;
export const FILE_PRIVATE_READ = 8;
export const FILE_PRIVATE_WRITE = 9;
export const FILE_PRIVATE_REMOVE = 10;
export const FILE_PRIVATE_LIST = 11;

export const FILE_CHANGE_CREATED = 1;
export const FILE_CHANGE_MODIFIED = 2;
export const FILE_CHANGE_REMOVED = 3;
export const FILE_CHANGE_RENAMED = 4;
export const FILE_CHANGE_RESCAN = 5;

export const BG_AVAILABILITY = 1;
export const BG_REGISTER = 2;
export const BG_REQUEST = 3;
export const BG_UNREGISTER = 4;

export const PKG_EVENT_ITEM = 1;
export const PKG_EVENT_END = 2;
export const PKG_EVENT_ERROR = 3;

export const PLATFORM_HOSTLESS = 0;
export const PLATFORM_IOS = 1;
export const PLATFORM_MACOS = 2;
export const PLATFORM_ANDROID = 3;
export const PLATFORM_WINDOWS = 4;
export const PLATFORM_LINUX = 5;
export const PLATFORM_WEB = 6;
export const PLATFORM_WATCHOS = 7;

export const STREAM_LATEST = 1;
export const STREAM_EVERY = 2;

export const HTTP_BODY_NONE = 0;
export const HTTP_BODY_BYTES = 1;
export const HTTP_BODY_STREAM = 2;
export const HTTP_BODY_FILE = 3;

export const HTTP_RESPONSE_STREAM = 0;
export const HTTP_RESPONSE_FILE = 1;

export const TRANSFER_START_DOWNLOAD = 1;
export const TRANSFER_START_UPLOAD = 2;
export const TRANSFER_LIST = 3;
export const TRANSFER_CANCEL = 4;
export const TRANSFER_STATUS = 5;
export const TRANSFER_FORGET = 6;

export const NET_ERR_OTHER = 0;
export const NET_ERR_TIMEOUT = 1;
export const NET_ERR_NO_CONNECTION = 2;
export const NET_ERR_NAME_NOT_FOUND = 3;
export const NET_ERR_TLS = 4;
export const NET_ERR_REFUSED_BY_GRANT = 5;
export const NET_ERR_CANCELLED = 6;
export const NET_ERR_HTTP_STATUS = 7;
export const NET_ERR_INVALID_INPUT = 8;
export const NET_ERR_PROTOCOL = 9;

export const TRANSFER_EVENT_PROGRESS = 1;
export const TRANSFER_EVENT_COMPLETED = 2;
export const TRANSFER_EVENT_FAILED = 3;
export const TRANSFER_EVENT_CANCELLED = 4;

export const WS_TEXT = 1;
export const WS_BINARY = 2;
export const WS_PING = 3;
export const WS_PONG = 4;
