//! Navigation, command palette and preference labels. Never translate user data.
thread_local! {pub(super) static RUSSIAN:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) fn tr(text: &str) -> &str {
    if !RUSSIAN.get() {
        return text;
    }
    match text {
        "Inherit" => "Наследовать",
        "Request only" => "Только запрос",
        "Disable auth" => "Без авторизации",
        "Share OAuth with folder" => "Общий OAuth для папки",
        "Stop sharing OAuth" => "Отключить общий OAuth",
        "No explicit request credentials" => "Отдельные данные входа не заданы",
        "Folder login unavailable" => "Войдите заново для этой папки",
        "Folder login belongs to another origin" => "Вход для папки привязан к другому адресу",
        "Request and folder authorization disabled for this environment" => {
            "Авторизация запроса и папки выключена для этого окружения"
        }
        "Searching JSON…" => "Поиск по JSON…",
        "JSONPath cancelled" => "Поиск JSONPath отменён",
        "JSONPath exceeds 4 KiB" => "Выражение JSONPath превышает 4 КиБ",
        "OpenAPI editor" => "Редактор OpenAPI",
        "Check active response" => "Проверить текущий ответ",
        "Operation ID or METHOD /path" => "ID операции или МЕТОД /путь",
        "Open file" => "Открыть файл",
        "Validate and compare" => "Проверить и сравнить",
        "Save a copy" => "Сохранить копию",
        "Open a file or paste YAML or JSON" => "Откройте файл или вставьте YAML или JSON",
        "Save a copy or clear the editor before opening another file" => {
            "Сохраните копию или очистите редактор перед открытием другого файла"
        }
        "Send a request first. A complete response up to 4 MiB is required." => {
            "Отправьте запрос. Нужен полный ответ до 4 МиБ."
        }
        "Copy saved" => "Копия сохранена",
        "Checking…" => "Проверка…",
        "Edit local mock routes…" => "Маршруты локального мока…",
        "Use OpenAPI examples" => "Взять примеры OpenAPI",
        "Routes" => "Маршруты",
        "Reset data" => "Сбросить данные",
        "Mock data cleared" => "Данные мока удалены",

        "Open in Runner" => "Открыть в Runner",
        "Close the current Runner first" => "Сначала закройте текущий запуск Runner",
        "All" => "Все",
        "Client stream" => "Клиентский поток",
        "Server stream" => "Серверный поток",
        "Bidirectional stream" => "Двунаправленный поток",
        "Wait for each reply" => "Ждать ответ на каждое сообщение",
        "Message interval, ms" => "Интервал сообщений, мс",
        "First replies (blank for all)" => "Первые ответы (пусто для всех)",
        "Sample 1 to 128 replies from a server stream" => {
            "Выберите от 1 до 128 ответов из серверного потока"
        }
        "Use a message interval from 0 to 60000 ms" => {
            "Укажите интервал сообщений от 0 до 60000 мс"
        }
        "Reply pacing requires bidirectional streaming" => {
            "Ожидание каждого ответа доступно для двунаправленных потоков"
        }
        "Stream ended before the requested sample" => {
            "Поток завершился до получения нужного числа ответов"
        }
        "Incomplete gRPC message exchange" => "Обмен сообщениями gRPC не завершён",
        "gRPC response limit exceeded" => "Превышен лимит ответа gRPC",
        "Sample" => "Выборка",
        "First reply" => "Первый ответ",
        "Sent / received" => "Отправлено / получено",
        "gRPC steps are temporary. Save the call in the gRPC client." => {
            "Шаги gRPC временные. Сохраните вызов в клиенте gRPC."
        }
        "Use JSON checks, scripts or time limits with gRPC" => {
            "Для gRPC доступны проверки JSON, скрипты и лимиты времени"
        }
        "gRPC call failed" => "Не удалось выполнить вызов gRPC",
        "gRPC call timed out" => "Истекло время вызова gRPC",
        "Open scenario file" => "Открыть файл сценария",
        "Export scenario" => "Экспорт сценария",
        "Export scenario as plain JSON?" => "Экспортировать сценарий в открытом виде?",
        "Includes names, script source, checks and all input rows. WebAssembly plugins stay local. Remove sensitive data first." => {
            "В файл попадут имена, исходный код скриптов, проверки и все строки данных. Плагины WebAssembly останутся на этом компьютере. Удалите конфиденциальные данные перед экспортом."
        }
        "Scenario exported" => "Сценарий экспортирован",
        "Scenario request missing" => "Запрос сценария не найден",
        "Ambiguous scenario request path" => "Путь к запросу неоднозначен",
        "Duplicate scenario request" => "Повтор запроса в сценарии",
        "Scenario name" => "Название сценария",
        "Next name" => "Следующее имя",
        "Next saved scenario name" => "Следующее название сценария",
        "Choose Load scenario to apply" => "Для применения нажмите «Загрузить сценарий»",
        "Use a scenario name of up to 80 characters" => {
            "Название сценария не должно превышать 80 символов"
        }
        "Allow step actions for this run?" => "Разрешить действия шагов для этого запуска?",
        "steps with temporary variable actions" => "шагов с временными переменными",
        "Action response header missing" => "В ответе нет заголовка для действия",
        "JSON rules (schema, numbers, captures)" => "Правила JSON (schema, numbers, captures)",
        "JSON Schema mismatch" => "Ответ не соответствует JSON Schema",
        "JSON number outside range" => "Число в JSON вне диапазона",
        "Expected a JSON number in range" => "Нужно число в допустимом диапазоне",
        "Invalid JSON rules" => "Некорректные правила JSON",
        "Invalid or external JSON Schema" => "Схема некорректна или содержит внешние ссылки",
        "Use an interval of 1 ms to 24 h" => "Задайте интервал от 1 мс до 24 ч",
        "Repeat GET, HEAD or OPTIONS · 30s, 250ms, 1.5s, 2min" => {
            "Повтор GET, HEAD или OPTIONS · 30 с, 250 мс, 1,5 с, 2 мин"
        }
        "Request Runner" => "Серийный запуск HTTP",
        "Run folder…" => "Запустить папку…",
        "Load iteration data" => "Загрузить данные для повторов",
        "Row" => "Строка",
        "Reading data file" => "Чтение файла",
        "Run once per input row with {{row.name}}" => {
            "Запуск для каждой строки файла с переменными {{row.name}}"
        }
        "Previous column" => "Предыдущий столбец",
        "Next column" => "Следующий столбец",
        "Previous row" => "Предыдущая строка",
        "Next row" => "Следующая строка",
        "Column variable" => "Имя переменной",
        "Reveal" => "Показать",
        "Show or hide this value" => "Показать или скрыть значение",
        "Remove data" => "Убрать данные",
        "Keep input variables out of the server address" => {
            "Не подставляйте данные из файла в адрес сервера"
        }
        "Use CSV with headers or a JSON array of flat objects" => {
            "Нужен CSV с заголовками или массив JSON с плоскими объектами"
        }
        "Use 1–10000 rows, up to 64 columns and 100000 cells" => {
            "Допустимо от 1 до 10 000 строк, до 64 столбцов и 100 000 ячеек"
        }
        "Choose a data file up to 4 MiB" => "Выберите файл до 4 МиБ",
        "Use unique, nonempty column names" => "Укажите непустые имена столбцов без повторов",
        "Cannot read data file" => "Не удалось прочитать файл",
        "Assign a unique name to each column using letters, digits or underscores" => {
            "Для каждого столбца нужно своё имя из латинских букв, цифр и подчёркиваний"
        }
        "Iterations" => "Повторы",
        "Check" => "Проверить",
        "Checks" => "Правила",
        "Step checks and outputs" => "Проверки шага и передача значения",
        "Copy checks" => "Копировать проверки",
        "Copied step checks in selection order" => "Проверки скопированы в порядке выбранных шагов",
        "Replace literal expectations with variables before copying" => {
            "Замените ожидаемые значения переменными перед копированием"
        }
        "Check list is empty or too large" => "Список проверок пуст или слишком велик",
        "Move up  Ctrl+↑" => "Выше  Ctrl+↑",
        "Move down  Ctrl+↓" => "Ниже  Ctrl+↓",
        "Save scenario" => "Сохранить сценарий",
        "Load scenario" => "Открыть сценарий",
        "Scenario saved locally" => "Сценарий сохранён локально",
        "Scenario loaded" => "Сценарий загружен",
        "No saved scenario here" => "Здесь пока нет сохранённого сценария",
        "Save the requests before saving a scenario" => "Сначала сохраните выбранные запросы",
        "Saved scenario has unavailable steps" => "Часть шагов сценария недоступна",
        "Review the full scenario before running it again" => {
            "Проверьте сценарий перед повторным запуском"
        }
        "Status" => "Статус",
        "Max time, ms" => "Лимит, мс",
        "Required header" => "Обязательный заголовок",
        "JSON pointer" => "Путь JSON Pointer",
        "Equals" => "Равно",
        "Pass as" => "Передать как",
        "Apply" => "Применить",
        "Clear rules" => "Сбросить правила",
        "Step checks run in addition to the checks for all requests." => {
            "Проверки шага действуют вместе с общими проверками."
        }
        "A pointer checks existence. Pass as creates a temporary variable for later steps. Use concurrency 1." => {
            "Путь проверяет наличие поля. Чтобы передать значение следующим шагам, укажите имя переменной и задайте один поток."
        }
        "Values reset on each iteration. A failed step stops the scenario." => {
            "Каждый повтор начинает с пустых переменных сценария. Ошибка останавливает запуск."
        }
        "Use a status from 100 to 599" => "Укажите статус от 100 до 599",
        "Use a positive time limit" => "Укажите положительный лимит времени",
        "Use a JSON pointer like /data/id" => "Укажите путь в формате /data/id",
        "Select a JSON field first" => "Сначала выберите поле JSON",
        "Use letters, digits or underscores for the output name" => {
            "В имени допустимы латинские буквы, цифры и подчёркивания"
        }
        "Use a variable like {{order_id}}" => "Укажите переменную в формате {{order_id}}",
        "Step rule is too long" => "Слишком длинное правило",
        "Expected" => "Ожидалось",
        "received" => "получено",
        "Time limit" => "Лимит времени",
        "elapsed" => "прошло",
        "values hidden" => "значения скрыты",
        "Step status mismatch" => "Неожиданный статус шага",
        "Step too slow" => "Шаг превысил лимит времени",
        "A step failed. Remaining requests were skipped." => {
            "Шаг завершился с ошибкой. Оставшиеся запросы пропущены."
        }
        "Header missing" => "Нет заголовка",
        "JSON limit, KiB" => "Лимит JSON, КиБ",
        "Use a JSON limit from 1 to 512 KiB" => "Укажите лимит JSON от 1 до 512 КиБ",
        "JSON check blocked by body limit" => "Проверка JSON не выполнена из-за размера ответа",
        "Incomplete JSON body" => "Неполный ответ JSON",
        "Invalid JSON body" => "Ошибка формата JSON",
        "JSON field missing" => "Нет поля JSON",
        "Expected a JSON scalar" => "Нужно число, строка или логическое значение",
        "Expected variable unavailable" => "Переменная для сравнения недоступна",
        "JSON value mismatch" => "Другое значение поля JSON",
        "Cannot pass this value" => "Значение нельзя передать",
        "Select all steps that pass values or clear their outputs" => {
            "Выберите шаги, передающие значения, или уберите передачу"
        }
        "Use a different output name for each step" => {
            "Укажите разные имена переменных для каждого шага"
        }
        "Set concurrency to 1 to pass values" => "Для передачи значений задайте один поток",
        "Expected status" => "Ожидаемый статус",
        "Content-Type (optional)" => "Content-Type (необязательно)",
        "Use a status like 201, 2xx or 200-399" => "Укажите статус, например 201, 2xx или 200-399",
        "Use a media type like application/json" => "Укажите тип данных, например application/json",
        "Unexpected status" => "Другой статус",
        "Unexpected Content-Type" => "Другой Content-Type",
        "Plugins" => "Плагины",
        "Plugins  Ctrl+P" => "Плагины  Ctrl+P",
        "Done" => "Готово",
        "Response checks" => "Проверки ответа",
        "Add .wasm" => "Добавить .wasm",
        "Enable" => "Включить",
        "HTTP status" => "Код ответа",
        "Disable" => "Выключить",
        "Enabled" => "Включён",
        "Disabled" => "Выключен",
        "No plugins installed" => "Плагины не установлены",
        "Select the fields each check can read, then enable it." => {
            "Выберите доступные поля для каждого плагина и включите его."
        }
        "Share status" => "Передавать код ответа",
        "Share media type" => "Передавать тип данных",
        "Closing Runner resets permissions and disables saved checks." => {
            "При закрытии серии плагины отключаются, права сбрасываются."
        }
        "Plugins are removed when you close Runner." => "Плагины действуют до закрытия серии.",
        "Plugin check failed" => "Проверка не пройдена",
        "Plugin execution failed" => "Ошибка плагина",
        "Plugin exceeds 128 KiB" => "Плагин больше 128 КиБ",
        "Invalid WebAssembly check" => "Некорректный модуль проверки WebAssembly",
        "Unsupported plugin imports" => "Модуль запрашивает недоступные функции",
        "Cannot load plugins" => "Не удалось загрузить плагины",
        "Cannot save plugins" => "Не удалось сохранить плагины",
        "Choose a local .wasm file" => "Выберите локальный файл .wasm",
        "Plugin already installed" => "Плагин уже установлен",
        "Up to four plugins per workspace" => "До четырёх плагинов в каждом пространстве",
        "Loading plugins…" => "Загрузка плагинов…",
        "Concurrency" => "Параллельно",
        "Interval, ms" => "Интервал, мс",
        "Timeout, s" => "Тайм-аут, с",
        "Delay, ms" => "Задержка, мс",
        "Clear delay" => "Убрать задержку",
        "+ Delay" => "+ Задержка",
        "Wait before each start, ms" => "Задержка перед стартом, например 250 мс, 1,5 с, 2 мин",
        "Concurrency 1 runs in order. Interval sets minimum spacing between starts." => {
            "При параллельности 1 запросы идут по очереди. Интервал задаёт минимальную паузу между стартами."
        }
        "Select all" => "Выбрать все",
        "Clear selection" => "Снять выбор",
        "Stop on error" => "Остановить при ошибке",
        "Run" => "Запустить",
        "Pause" => "Пауза",
        "Paused" => "Пауза",
        "Resume" => "Продолжить",
        "Stop" => "Остановить",
        "Stopped" => "Остановлено",
        "Finished" => "Завершено",
        "Running" => "В работе",
        "Minimize" => "Свернуть",
        "Errors" => "Ошибок",
        "Error" => "Ошибка",
        "Retry failed" => "Повторить неудачные",
        "New run" => "Новый запуск",
        "Diff" => "Сравнить",
        "View response" => "Открыть ответ",
        "Open web preview" => "Открыть веб-просмотр",
        "Run trusted template scripts in a private WebView2 window" => {
            "Запустить скрипты доверенного шаблона в отдельном окне WebView2"
        }
        "Could not open web preview. Check WebView2, the template and asset hashes" => {
            "Не удалось открыть веб-просмотр. Проверьте WebView2, шаблон и хеши файлов"
        }
        "With assets…" => "С библиотеками…",
        "Choose a local script and stylesheet manifest" => {
            "Выбрать локальный список скриптов и стилей"
        }
        "Loading preview…" => "Загрузка предпросмотра…",
        "Visualizer input" => "Поле визуализатора",
        "Visualizer stopped or exceeded its limits" => {
            "Визуализатор остановлен или превысил лимиты"
        }
        "Compare with selected response" => "Сравнить с выбранным ответом",
        "Export timings and statuses" => "Экспорт времени и статусов",
        "Preview memory limit reached" => "Лимит памяти для предпросмотра исчерпан",
        "Report saved" => "Отчёт сохранён",
        "Could not save report" => "Не удалось сохранить отчёт",
        "Open or save an HTTP request first" => "Сначала откройте или сохраните HTTP-запрос",
        "Select an HTTP request" => "Выберите HTTP-запрос",
        "Use 1–10,000 requests per run" => "За запуск можно отправить от 1 до 10 000 запросов",
        "Iterations must be 1–10,000" => "Укажите от 1 до 10 000 повторов",
        "Concurrency must be 1–32" => "Параллельно можно отправлять от 1 до 32 запросов",
        "Delay must be 0–86,400,000 ms" => "Укажите задержку от 0 до 86 400 000 мс",
        "Timeout must be 1–3600 s" => "Укажите тайм-аут от 1 до 3600 секунд",
        "Request unavailable" => "Запрос недоступен",
        "Check selected HTTP request URLs" => "Проверьте адреса выбранных HTTP-запросов",
        "Restore the original environment to retry" => "Для повтора вернитесь в исходное окружение",
        "potential writes" => "могут изменить данные",
        "Run against production?" => "Отправить запросы в production?",
        "Run requests that may change data?" => "Отправить запросы, которые могут изменить данные?",
        "Worker interrupted" => "Выполнение прервано",
        "Remove" => "Удалить",
        "Remove header" => "Удалить заголовок",
        "Remove row" => "Удалить строку",
        "Remove variable" => "Удалить переменную",
        "Include in request" => "Включить в запрос",
        "OAuth 2.0 · Sign in or disconnect" => "OAuth 2.0 · Войти или отключить",
        "Proxy and TLS certificates…" => "Прокси и сертификаты TLS…",
        "Preview resolved URL" => "Проверить итоговый URL",
        "Save JSONPath to environment on success" => "Сохранять JSONPath в окружение после успеха",
        "Start / stop periodic requests" => "Включить или остановить повторы",
        "Open PDF or audio in default viewer…" => "Открыть PDF или аудио…",
        "Query XML with XPath…" => "Поиск по XML через XPath…",
        "Settings" => "Настройки",
        "Keyboard shortcuts" => "Горячие клавиши",
        "Reopen closed tab" => "Открыть закрытую вкладку",
        "Pin / unpin tab" => "Закрепить или открепить вкладку",
        "Close other clean tabs" => "Закрыть остальные сохранённые вкладки",
        "Add / remove favorite" => "Добавить в избранное или убрать",
        "Favorites" => "Избранное",
        "Toggle Zen mode" => "Режим без отвлечений",
        "Maximize / restore response" => "Развернуть или свернуть ответ",
        "New request" => "Новый запрос",
        "Open request" => "Открыть запрос",
        "gRPC client…" => "Клиент gRPC…",
        "Select a method" => "Выберите метод",
        "Server origin" => "Адрес сервера",
        "Send" => "Отправить",
        "Messages" => "Сообщения",
        "Follow latest" => "К последнему",
        "Outgoing" => "Исходящее",
        "Incoming" => "Входящее",
        "Schema file" => "Файл схемы",
        "Saved locally" => "Сохранено локально",
        "Call restored" => "Вызов загружен",
        "Saved call name" => "Название вызова",
        "Open saved" => "Открыть",
        "Save call" => "Сохранить вызов",
        "Enter a call name" => "Введите название вызова",
        "No saved calls" => "Нет сохранённых вызовов",
        "Headers and trailers" => "Заголовки и трейлеры",
        "Deadline, seconds" => "Лимит, секунды",
        "Start stream" => "Открыть поток",
        "Finish sending" => "Завершить отправку",
        "Waiting for messages" => "Ожидание сообщений",
        "Send one JSON message at a time" => "Отправляйте JSON по одному",
        "Message queued" => "В очереди на отправку",
        "Stream busy. Try again" => "Очередь заполнена. Повторите отправку",
        "Stream closed" => "Поток закрыт",
        "Stream finished" => "Поток завершён",
        "Sending finished" => "Отправка завершена",
        "Receiving" => "Приём сообщений",
        "Filter methods" => "Фильтр методов",
        "Open .proto" => "Открыть .proto",
        "Choose a local schema or use reflection" => {
            "Откройте локальную схему или используйте Reflection"
        }
        "Request JSON" => "JSON запроса",
        "Invoke" => "Вызвать",
        "Request cancelled" => "Запрос отменён",
        "Working…" => "Выполнение…",
        "Reload reflection for this server" => "Загрузите схему этого сервера заново",
        "Enter an array for a client stream" => "Для клиентского потока нужен массив",
        "Cannot connect to gRPC server" => "Не удалось подключиться к серверу gRPC",
        "Reflection v1 is unavailable" => "Reflection v1 недоступен",
        "JSON does not match the request type" => "JSON не соответствует типу запроса",
        "Enter an http or https server origin" => "Укажите адрес сервера с http или https",
        "Invalid or incomplete protobuf schema" => "Некорректная или неполная схема protobuf",
        "Focus URL" => "Перейти к URL",
        "Send or connect" => "Отправить или подключиться",
        "Cancel or disconnect" => "Отменить или отключиться",
        "Save request" => "Сохранить запрос",
        "Duplicate request" => "Дублировать запрос",
        "Rename request" => "Переименовать запрос",
        "Close tab" => "Закрыть вкладку",
        "Next tab" => "Следующая вкладка",
        "MCP tools…" => "Инструменты MCP…",
        "Close MCP before restarting" => "Закройте MCP перед перезапуском",
        "MCP endpoint" => "Адрес сервера MCP",
        "Local executable" => "Полный путь к программе",
        "Server arguments" => "Аргументы сервера",
        "Use a trusted executable and a JSON array of strings. The process runs with your permissions. Avoid secrets in arguments." => {
            "Укажите доверенную программу и массив строк JSON. Она получит ваши права доступа. Не передавайте секреты в аргументах."
        }
        "Start server" => "Запустить сервер",
        "Start this local MCP server with your permissions? It can read and change files." => {
            "Запустить локальный сервер MCP с вашими правами? Он сможет читать и изменять файлы."
        }
        "Call this local tool with the displayed arguments? It may change files." => {
            "Вызвать локальный инструмент с этими параметрами? Он может изменить файлы."
        }
        "Refresh tools" => "Обновить список",
        "Enter an absolute path to a local executable" => {
            "Укажите полный путь к локальной программе"
        }
        "Enter arguments as a JSON array of strings" => {
            "Введите аргументы в виде массива строк JSON"
        }
        "Could not start the MCP server" => "Не удалось запустить сервер MCP",
        "MCP server stopped. Disconnect and start again" => {
            "Сервер остановлен. Отключитесь и запустите его заново"
        }
        "Tool list changed. Refresh before calling" => {
            "Список изменился. Обновите его перед вызовом"
        }
        "MCP reply exceeds 1 MiB" => "Ответ MCP превышает 1 МиБ",
        "Invalid MCP response" => "Некорректный ответ MCP",
        "Activity" => "Журнал",
        "Load profile" => "Загрузить профиль",
        "Save profile" => "Сохранить профиль",
        "Connection name" => "Имя подключения",
        "Connect with OAuth" => "Подключиться с OAuth",
        "Enter a connection name" => "Введите имя подключения",
        "Review connection settings" => "Проверьте параметры подключения",
        "Sign in on the active HTTP request first" => "Сначала войдите через активный HTTP-запрос",
        "Filter catalog" => "Фильтр каталога",
        "Refresh catalog" => "Обновить каталог",
        "Read resource" => "Прочитать ресурс",
        "Get prompt" => "Получить шаблон",
        "Catalog" => "Каталог",
        "Select an item to inspect its definition" => "Выберите элемент для просмотра",
        "Send this request to the connected MCP server?" => {
            "Отправить этот запрос подключённому серверу MCP?"
        }
        "Select a tool to view its input schema" => "Выберите инструмент для просмотра схемы",
        "Tool definition" => "Описание инструмента",
        "JSON arguments" => "Аргументы JSON",
        "Call tool" => "Вызвать инструмент",
        "Tool result" => "Результат вызова",
        "Scripts" => "Скрипты",
        "Disconnected" => "Соединение закрыто",
        "Before connect" => "До подключения",
        "After connect" => "После подключения",
        "After response" => "После ответа",
        "After disconnect" => "После отключения",
        "Enable scripts" => "Включить скрипты",
        "Use trusted scripts only. Scripts can read session data and send HTTP requests to this server. Closing this dialog clears the scripts." => {
            "Используйте доверенные скрипты. Они могут читать данные сеанса и отправлять HTTP-запросы этому серверу. При закрытии окна скрипты удаляются."
        }
        "Install the Postman sandbox to run MCP scripts" => {
            "Для скриптов MCP установите Postman Sandbox"
        }
        "MCP script failed" => "Ошибка скрипта MCP",
        "MCP connection skipped" => "Скрипт отменил подключение MCP",
        "Invalid MCP script connection" => "Скрипт задал недопустимые параметры MCP",
        "MCP script state exceeds its limit" => "Превышен лимит данных скрипта MCP",
        "Invalid MCP arguments" => "Недопустимые аргументы MCP",
        "Waiting for MCP…" => "Ожидание ответа MCP…",
        "MCP timeout" => "Время ожидания MCP истекло",
        "MCP connection failed" => "Ошибка подключения к MCP",
        "MCP server refused the request" => "Сервер MCP отклонил запрос",
        "Call this tool with the displayed arguments? It may change remote data." => {
            "Вызвать инструмент с этими аргументами? Данные на сервере могут измениться."
        }
        "MCP session expired. Reconnect before calling again." => {
            "Сессия истекла. Подключитесь заново."
        }
        "Enter a JSON object" => "Введите объект JSON",
        "MCP server returned a JSON-RPC error" => "Сервер MCP вернул ошибку JSON-RPC",
        "Use an HTTPS endpoint or loopback IP without credentials, query or fragment" => {
            "Укажите HTTPS или локальный IP без данных входа, параметров и фрагмента"
        }
        "Previous tab" => "Предыдущая вкладка",
        "Paste cURL" => "Вставить cURL",
        "Import OpenAPI, Swagger, HAR, Postman or Insomnia…" => {
            "Импорт OpenAPI, Swagger, HAR, Postman или Insomnia…"
        }
        "Invalid HAR entries" => "Некорректный список запросов HAR",
        "HAR exceeds 10,000 entries" => "В HAR больше 10 000 записей",
        "No supported HTTP requests in this HAR" => "В HAR нет поддерживаемых HTTP-запросов",
        "Import specification from URL…" => "Импорт спецификации по URL…",
        "Generate code template…" => "Сгенерировать пример кода…",
        "Copy redacted cURL" => "Скопировать cURL без значений",
        "Git sync" => "Синхронизация Git",
        "Postman paused" => "Postman приостановлен",
        "Postman Auto" => "Автосинхронизация Postman",
        "Resolve conflicts before syncing" => "Разрешите конфликты перед синхронизацией",
        "Review the changes before applying" => "Проверьте изменения перед записью",
        "Mirror synced" => "Локальная копия синхронизирована",
        "Edit resources only. Keep the binding and original IDs." => {
            "Правьте только resources. Сохраните binding и исходные ID."
        }
        "Saved locally. Preview to upload edits." => {
            "Сохранено локально. Для отправки сначала проверьте изменения."
        }
        "API key or leave blank for POSTMAN_API_KEY" => {
            "Ключ API или пустое поле для POSTMAN_API_KEY"
        }
        "Save or discard your local edits first" => "Сначала сохраните или отмените правки",
        "Private mirror path" => "Путь к локальной копии",
        "Cannot open the selected file" => "Не удалось открыть выбранный файл",
        "Sync interrupted" => "Синхронизация прервана",
        "Keep the mirror and its .base file private. They store shared variables in plain text. Cloud calls use your API quota." => {
            "Храните локальную копию и файл .base в закрытой папке. Общие переменные записываются открытым текстом. Обращения к облаку расходуют квоту API."
        }
        "Edit mirror" => "Изменить копию",
        "Discard edits" => "Отменить правки",
        "Save locally" => "Сохранить локально",
        "Change settings" => "Изменить настройки",
        "Postman API key" => "Ключ API Postman",
        "Enter the collection UID and optional resource IDs" => {
            "Укажите UID коллекции и при необходимости ID других ресурсов"
        }
        "Open manifest" => "Открыть манифест",
        "Postman manifest" => "Манифест Postman",
        "Open mirror" => "Открыть копию",
        "New mirror" => "Создать копию",
        "Download" => "Скачать",
        "Upload" => "Отправить",
        "Merge and upload" => "Объединить и отправить",
        "Conflict" => "Конфликт",
        "Includes removals" => "Есть удаления",
        "Allow uploads" => "Разрешить отправку",
        "Allow removals" => "Разрешить удаления",
        "Auto sync runs every 5 minutes while this workspace is open. It pauses on conflicts, cloud removals or errors. Closing this panel keeps auto sync running." => {
            "Синхронизация каждые 5 минут, пока открыто рабочее пространство. Конфликты, удаления в облаке и ошибки останавливают её. Закрытие панели оставляет синхронизацию включённой."
        }
        "Preview changes" => "Проверить изменения",
        "Stop auto sync" => "Остановить автосинхронизацию",
        "Start auto sync" => "Включить автосинхронизацию",
        "Apply changes" => "Применить изменения",
        "Invalid Postman Cloud manifest" => "Проверьте манифест Postman Cloud",
        "Invalid mirror or Postman resource identity" => {
            "Проверьте формат локальной копии и ID ресурсов Postman"
        }
        "Cannot access the Postman mirror or its state" => {
            "Нет доступа к локальной копии Postman или её состоянию"
        }
        "A local or remote document changed during sync. Review the new plan" => {
            "Данные изменились во время синхронизации. Проверьте изменения ещё раз"
        }
        "Postman mirror is already in use" => "Локальная копия Postman уже занята",
        "Choose an absolute path for the mirror" => "Укажите полный путь к локальной копии",
        "Set POSTMAN_API_KEY for Postman Cloud" => {
            "Введите ключ API Postman или задайте POSTMAN_API_KEY"
        }
        "Unexpected Postman API response" => "Неожиданный ответ API Postman",
        "Postman API request failed" => "Запрос к API Postman не выполнен",
        "Postman API response is too large" => "Слишком большой ответ API Postman",
        "Postman rejected the API key or resource permission" => {
            "Postman отклонил ключ API или ограничил доступ"
        }
        "Postman resource not found" => "Ресурс Postman не найден",
        "Postman changed during sync. Review the new plan" => {
            "Данные Postman изменились. Проверьте изменения ещё раз"
        }
        "Postman API rate limit reached" => "Достигнут лимит запросов Postman",
        "Auto sync paused. Review the changes manually." => {
            "Автосинхронизация приостановлена. Проверьте изменения вручную."
        }
        "Missing local mirror. Restore it or choose a new path" => {
            "Восстановите локальную копию или укажите новый путь"
        }
        "Supply the unmasked shared secret before replacing variables" => {
            "Перед заменой переменных укажите полное значение общего секрета"
        }
        "Use one alias per Postman package" => {
            "Укажите по одному псевдониму для каждого пакета Postman"
        }
        "Postman returned different content after saving. Inspect both copies" => {
            "После записи данные в Postman отличаются. Сверьте обе копии"
        }
        "Git conflict" => "Конфликт Git",
        "Use the remote destination and request data together?" => {
            "Взять адрес и данные запроса из Git вместе?"
        }
        "Use the local destination and request data together?" => {
            "Оставить локальный адрес и данные запроса вместе?"
        }
        "Unpublished choices" => "Решения без публикации",
        "Apply local deletion" => "Подтвердить локальное удаление",
        "Apply remote deletion" => "Подтвердить удаление из Git",
        "Delete this item and its contents despite changes on the other side?" => {
            "Удалить элемент с содержимым, несмотря на правки в другой копии?"
        }
        "Keep this item and its contents despite deletion on the other side?" => {
            "Сохранить элемент с содержимым, несмотря на удаление в другой копии?"
        }
        "Review the item and parent IDs. A folder deletion includes its contents." => {
            "Проверьте ID элемента и папок. При удалении папки удаляется и её содержимое."
        }
        "Apply the remote structure for this conflict?" => {
            "Для этого конфликта применить структуру из Git?"
        }
        "Apply the local structure for this conflict?" => {
            "Для этого конфликта применить локальную структуру?"
        }
        "Use the remote value for this field?" => "Взять значение этого поля из Git?",
        "Use the local value for this field?" => "Оставить локальное значение этого поля?",
        "Git paused" => "Git приостановлен",
        "Syncing…" => "Синхронизация…",
        "Sync name" => "Имя ветки",
        "Git repository" => "Репозиторий Git",
        "Shared encryption key" => "Общий ключ шифрования",
        "New key" => "Создать ключ",
        "Copy key" => "Копировать ключ",
        "Sync now" => "Синхронизировать",
        "Enable encrypted sync" => "Включить синхронизацию с шифрованием",
        "Stop sync" => "Остановить",
        "Use remote" => "Взять из Git",
        "Keep local" => "Оставить локальную версию",
        "Published" => "Отправлено",
        "Received" => "Получено",
        "Up to date" => "Изменений нет",
        "Continue" => "Продолжить",
        "Sync stopped" => "Синхронизация остановлена",
        "Both copies changed. Choose which to keep. Remote commit" => {
            "Обе копии изменились. Выберите версию. Коммит в Git"
        }
        "Use a trusted HTTPS remote or an absolute local bare repository path." => {
            "Укажите адрес доверенного репозитория по HTTPS или полный путь к локальному bare-репозиторию."
        }
        "Save a copy of the key before leaving this workspace" => {
            "Сохраните ключ перед сменой рабочего пространства"
        }
        "Key copied. Save it privately and clear your clipboard" => {
            "Ключ скопирован. Сохраните его в безопасном месте и очистите буфер обмена"
        }
        "Every 20 seconds, publish saved collections and apply incoming changes. Anyone with the key can read and change requests, including inline credentials. Environments and history stay local." => {
            "Каждые 20 секунд приложение отправляет сохранённые коллекции и применяет изменения из Git. Владелец ключа может читать и менять запросы, включая пароли в них. Окружения и история остаются на устройстве."
        }
        "Closing this dialog keeps sync active. Switching workspaces stops sync and forgets the key." => {
            "После закрытия окна синхронизация продолжится. При смене пространства она остановится, а ключ будет забыт."
        }
        "Invalid sync key or snapshot" => "Неверный ключ или повреждённые данные",
        "Enter a trusted HTTPS Git URL or absolute local repository path" => {
            "Укажите доверенный HTTPS-адрес Git или полный путь к локальному репозиторию"
        }
        "Invalid Git URL" => "Неверный адрес Git",
        "Do not include credentials, query or fragment in Git URL" => {
            "Уберите из адреса Git учётные данные, параметры и фрагмент"
        }
        "Use letters, digits, underscores or hyphens for the sync name" => {
            "Используйте латинские буквы, цифры, дефис или подчёркивание"
        }
        "Sync limit is 16 MiB and 10000 items" => {
            "Лимит синхронизации составляет 16 МиБ и 10 000 элементов"
        }
        "Remove file attachments before syncing this workspace" => {
            "Для синхронизации удалите вложенные файлы из запросов"
        }
        "Remote branch was removed. Sync paused" => "Ветка удалена. Синхронизация приостановлена",
        "Remote history changed. Sync paused" => {
            "История ветки изменилась. Синхронизация приостановлена"
        }
        "Save a collection or connect to a populated branch" => {
            "Сохраните коллекцию или подключитесь к ветке с данными"
        }
        "Git operation failed. Check access and connectivity" => {
            "Ошибка Git. Проверьте подключение и права доступа"
        }
        "Use a dedicated RustSomnia branch" => "Выберите отдельную ветку для RustSomnia",
        "Set your global Git name and email before publishing" => {
            "Укажите имя и почту в глобальных настройках Git"
        }
        "Install Git and add it to PATH" => "Установите Git и добавьте его в PATH",
        "Git timed out" => "Истекло время ожидания Git",
        "Branch changed during sync. Retry" => {
            "Ветка изменилась во время синхронизации. Повторите попытку"
        }
        "Push rejected. Check permissions or sync again" => {
            "Git отклонил отправку. Проверьте права или повторите синхронизацию"
        }
        "Cannot read sync state" => "Не удалось прочитать состояние синхронизации",
        "Cannot save sync state" => "Не удалось сохранить состояние синхронизации",
        "Waiting for saved tabs and an idle workspace" => {
            "Сохраните вкладки и завершите запросы, чтобы получить изменения"
        }
        "Applying remote revision" => "Применение изменений из Git",
        "Replace saved collections with the remote copy? Local changes will be lost." => {
            "Заменить коллекции версией из Git? Локальные изменения будут потеряны."
        }
        "Publish local collections as the next revision of this branch?" => {
            "Отправить локальные коллекции в эту ветку новым коммитом?"
        }
        "Export Insomnia v5 template…" => "Экспортировать шаблон Insomnia v5…",
        "Export collection template for Git…" => "Экспортировать шаблон коллекции для Git…",
        "Export saved HTTP templates?" => "Экспортировать сохранённые HTTP-запросы?",
        "Literal values become variables. Streams and file requests are omitted. Include names only after checking them for sensitive text." => {
            "Вместо значений будут переменные. Запросы с файлами и потоки пропускаются. Перед включением имён убедитесь, что в них нет секретов."
        }
        "Hide names" => "Скрыть имена",
        "Include names" => "Включить имена",
        "Exported" => "Экспортировано",
        "Could not export collection" => "Не удалось экспортировать коллекцию",
        "No saved HTTP requests to export" => "Нет сохранённых HTTP-запросов для экспорта",
        "Collection template is too large" => "Шаблон коллекции слишком большой",
        "Format JSON" => "Форматировать JSON",
        "Query JSON response…" => "Поиск по JSON…",
        "Compare with history" => "Сравнить с историей",
        "Recent responses" => "Последние ответы",
        "Environments" => "Окружения",
        "Manage session cookies" => "Управление cookies",
        "Cancel sign-in" => "Отменить вход",
        "Sign-in cancelled" => "Вход отменён",
        "Waiting for sign-in in your browser…" => "Ожидаем входа в браузере…",
        "OAuth sign-in declined" => "Провайдер OAuth отклонил вход",
        "OAuth sign-in failed" => "Не удалось войти через OAuth",
        "OAuth sign-in timed out" => "Время ожидания входа через OAuth истекло",
        "Signed in. OAuth overrides request auth in this environment." => {
            "Вход выполнен. Для запроса в этом окружении используется OAuth."
        }
        "Insert variable" => "Вставить переменную",
        "Send once with Digest, NTLM, AWS or OAuth 1.0…" => {
            "Разовый запрос с Digest, NTLM, AWS или OAuth 1.0…"
        }
        "Username" => "Имя пользователя",
        "Sending…" => "Отправка…",
        "Close" => "Закрыть",
        "Password" => "Пароль",
        "Access key ID" => "Идентификатор ключа",
        "Secret access key" => "Секретный ключ",
        "Service" => "Сервис",
        "Region" => "Регион",
        "Session token (optional)" => "Токен сессии, если есть",
        "Consumer key" => "Ключ клиента",
        "Consumer secret" => "Секрет клиента",
        "Access token" => "Токен доступа",
        "Token secret" => "Секрет токена",
        "Send once" => "Отправить один раз",
        "Send with these credentials?" => "Отправить с этими учётными данными?",
        "Direct connection. No saved credentials, history, cookies or redirects." => {
            "Прямое соединение без cookies и перенаправлений. Данные и история не сохраняются."
        }
        "Check the variables in this request" => "Проверьте переменные запроса",
        "Check all credential fields" => "Проверьте поля авторизации",
        "Remove existing authentication first" => "Сначала уберите текущую авторизацию",
        "Use HTTPS or a loopback IP without URL credentials or fragments" => {
            "Нужен HTTPS или локальный IP. Уберите данные входа и фрагмент из URL"
        }
        "HEAD did not request Digest authentication. Request not sent" => {
            "Сервер не запросил Digest для HEAD. Основной запрос не отправлен"
        }
        "No supported Digest challenge" => "Сервер не предложил поддерживаемый вариант Digest",
        "Authenticated request failed" => "Не удалось отправить запрос",
        "Windows authentication failed" => "Ошибка авторизации Windows",
        "Remove conflicting authentication or transport headers" => {
            "Уберите конфликтующие заголовки авторизации или транспорта"
        }
        "Use a text, JSON or form body" => "Поддерживаются текст, JSON и форма",
        "Switch workspace" => "Сменить рабочее пространство",
        "New folder" => "Новая папка",
        "Move to folder" => "Переместить в папку",
        "Delete request…" => "Удалить запрос…",
        "Extract URL query into Params" => "Перенести параметры URL в Params",
        "Toggle sidebar" => "Боковая панель",
        "Toggle response layout" => "Изменить расположение ответа",
        "Request timeout" => "Таймаут запроса",
        "Copy response page" => "Скопировать страницу ответа",
        "Save response body" => "Сохранить тело ответа",
        "Create local mock from response…" => "Создать локальный мок из ответа…",
        "Stop the current mock first" => "Сначала остановите текущий мок",
        "Send a request with a complete JSON response up to 64 KiB" => {
            "Нужен полный JSON-ответ до 64 КиБ из нового запроса"
        }
        "Could not start a local mock" => "Не удалось запустить локальный мок",
        "Local mock" => "Локальный мок",
        "Review field names before sharing on 127.0.0.1" => {
            "Проверьте имена полей перед запуском на 127.0.0.1"
        }
        "Start mock" => "Запустить мок",
        "Mock JSON" => "JSON для мока",
        "Copy URL" => "Скопировать URL",
        "Mock URL copied" => "Адрес мока скопирован",
        "Check for updates" => "Проверить обновления",
        "Command palette" => "Палитра команд",
        "Commands" => "Команды",
        "Commands  ▾" => "Команды  ▾",
        "Switch" => "Сменить",
        "Find" => "Поиск",
        "History" => "История",
        "+ Folder" => "+ Папка",
        "Open a saved request" => "Открыть сохранённый запрос",
        "Import file" => "Импорт",
        "Browse requests" => "Выбор запросов",
        "Add" => "Добавить",
        "Update" => "Обновить",
        "Unchanged" => "Без изменений",
        "Link only" => "Только связать",
        "Method / URL" => "Метод / URL",
        "Name" => "Имя",
        "Query" => "Параметры",
        "Repeated operation IDs" => "Число повторяющихся operationId",
        "Check the method and path before importing" => "Проверьте метод и путь перед импортом",
        "Choose match" => "Выбрать совпадение",
        "Choose an existing request" => "Выберите существующий запрос",
        "All matches are already linked" => "Все совпадения уже связаны с другими операциями",
        "Keep local edits" => "Сохранить правки",
        "Kept outside the spec" => "Сохранено вне схемы",
        "Update current" => "Обновить текущее",
        "Finish requests and save drafts before updating" => {
            "Перед обновлением завершите запросы и сохраните черновики"
        }
        "Updated. Open edits were kept" => "Обновлено. Правки на вкладках сохранены",
        "Existing environment and local edits stay in place" => {
            "Окружение и локальные правки сохранятся"
        }
        "Apply selected" => "Применить выбранное",
        "Filter by method, path, name or folder" => "Поиск по методу, пути, названию или папке",
        "Only matches" => "Только найденные",
        "Add matches" => "Добавить найденные",
        "No matches" => "Ничего не найдено",
        "Found" => "Найдено",
        "Selected" => "Выбрано",
        "Use concurrency 1 for JavaScript" => "Для JavaScript укажите один одновременный запрос",
        "Use Export scenario to include script source" => {
            "Для сохранения исходного кода скриптов используйте экспорт сценария"
        }
        "Before request JS" => "JS до запроса",
        "On message JS" => "JS при получении сообщения",
        "On-message JavaScript failed" => "Ошибка JavaScript при получении сообщения",
        "On-message scripts require gRPC" => "Скрипты для отдельных сообщений доступны в gRPC",
        "Install the Postman sandbox to run gRPC scripts" => {
            "Для скриптов gRPC установите Postman Sandbox"
        }
        "Skipped" => "Пропущено",
        "Script write denied" => "Скрипту запрещён запрос с записью",
        "Postman loop limit exceeded" => "Превышен лимит повторов Postman",
        "Ambiguous next request" => "Следующему запросу соответствуют несколько шагов",
        "Invalid next request" => "Некорректный переход к следующему запросу",
        "Next request is outside the selection" => "Следующий запрос отсутствует в выбранных шагах",
        "After response JS" => "JS после ответа",
        "Import scripts into Runner" => "Импортировать скрипты в Runner",
        "JavaScript excluded by default" => "По умолчанию JavaScript отключён",
        "Review JavaScript in step checks before running" => {
            "Перед запуском проверьте JavaScript в настройках шага"
        }
        "External or invalid scripts cannot be imported" => {
            "Внешние или некорректные скрипты импортировать нельзя"
        }
        "Omissions before script import" => "Пропуски до импорта скриптов",
        "JavaScript can read request credentials, enabled variables, metadata and responses and send additional requests to this server. Selecting a write also allows script writes. Run only trusted scripts." => {
            "JavaScript может читать данные авторизации запроса, активные переменные, метаданные и ответы, отправлять дополнительные запросы на этот сервер. Если выбран запрос с записью, скриптам тоже разрешена запись. Запускайте только доверенные скрипты."
        }
        "Allow JavaScript for this run?" => "Разрешить JavaScript для этого запуска?",
        "JavaScript requires one fixed HTTP origin without Host overrides" => {
            "Используйте один фиксированный адрес сервера без замены Host"
        }
        "JavaScript exceeds 128 KiB per step" => "Лимит JavaScript на шаг 128 КиБ",
        "JavaScript exceeds 2 MiB per run" => "Лимит JavaScript на запуск 2 МиБ",
        "JavaScript variable limit exceeded" => "Превышен лимит переменных JavaScript",
        "Invalid JavaScript or unavailable worker" => {
            "Ошибка синтаксиса JavaScript или процесс недоступен"
        }
        "Pre-request JavaScript failed" => "Ошибка JavaScript до запроса",
        "After-response JavaScript failed" => "Ошибка JavaScript после ответа",
        "Invalid JavaScript output" => "Некорректный результат JavaScript",
        "Invalid JavaScript variable" => "Недопустимая переменная JavaScript",
        "Invalid JavaScript header" => "Недопустимый заголовок JavaScript",
        "JavaScript requires a complete response" => "Для JavaScript нужен полный ответ",
        "JavaScript requires UTF-8" => "Для JavaScript требуется UTF-8",
        "Skipped Postman scripts" => "Пропущенные скрипты Postman",
        "Skipped requests or scripts" => "Пропущено запросов или скриптов",
        "Import selected" => "Импортировать",
        "New workspace" => "Новое рабочее пространство",
        "Check authentication and variables before sending." => {
            "Проверьте авторизацию и переменные перед отправкой."
        }
        "Close the current dialog and retry the import" => {
            "Закройте текущее окно и повторите импорт"
        }
        "Import cancelled" => "Импорт отменён",
        "Side by side" => "Рядом",
        "Stack" => "Друг под другом",
        "Exit Zen" => "Выйти из Zen",
        "Restore" => "Вернуть",
        "Save" => "Сохранить",
        "Saved" => "Сохранено",
        "Cancel" => "Отмена",
        "Saving…" => "Сохранение…",
        "Ready" => "Готово",
        "Send  ↵" => "Отправить  ↵",
        "Connect" => "Подключить",
        "Disconnect" => "Отключить",
        "Compare" => "Сравнить",
        "Ignore JSON fields" => "Исключить поля JSON",
        "Filter diff" => "Сравнить",
        "Ignore fields, e.g. request_id, timestamp" => {
            "Исключить поля, например request_id, timestamp"
        }
        "Use a shorter list of fields" => "Сократите список полей",
        "Send GET and compare" => "Отправить GET и сравнить",
        "Copy" => "Копия",
        "Format" => "Формат",
        "No environment" => "Без окружения",
        "Use as base" => "Назначить базовым",
        "Public variables only" => "Только открытые переменные",
        "Current base" => "Текущее базовое",
        "Remove base environment" => "Убрать базовое окружение",
        "Base environment updated" => "Базовое окружение изменено",
        "Generated at send" => "При отправке",
        "Settings · Search preferences" => "Настройки · Поиск",
        "Keyboard shortcuts · Select to change" => "Горячие клавиши · Выбери команду",
        "General · Request timeout" => "Основные · Таймаут запроса",
        "Keyboard · Customize shortcuts" => "Клавиатура · Изменить сочетания",
        "Keyboard · Reset shortcuts" => "Клавиатура · Сбросить сочетания",
        "Session · Restore tabs" => "Сессия · Восстановление вкладок",
        "Session · Recover drafts" => "Сессия · Восстановление черновиков",
        "Privacy · Keep request history" => "Приватность · История запросов",
        "Privacy · Clear history…" => "Приватность · Очистить историю…",
        "Safety · Confirm writes to production" => "Подтверждать изменения в production",
        "Layout · Show sidebar" => "Вид · Боковая панель",
        "Layout · Stack response" => "Вид · Ответ под запросом",
        "Appearance · Theme" => "Вид · Тема",
        "Appearance · Compact rows" => "Вид · Компактные строки",
        "Appearance · Reset zoom" => "Вид · Сбросить масштаб",
        "History · Filter by URL, method, status or UTC date" => {
            "История · URL, метод, статус или дата UTC"
        }
        "Request actions" => "Действия с запросом",
        "Toggle request tools" => "Показать или скрыть инструменты запроса",
        "Close request tools" => "Скрыть инструменты запроса",
        "Tools" => "Инструменты",
        "Actions" => "Действия",
        "REQUEST" => "ЗАПРОС",
        "RUN" => "ЗАПУСК",
        "SETTINGS" => "НАСТРОЙКИ",
        "EXPORT" => "ЭКСПОРТ",
        "Duplicate" => "Дублировать",
        "Rename" => "Переименовать",
        "Run series" => "Запустить серию",
        "Repeat on timer" => "Повтор по таймеру",
        "Stop polling" => "Остановить повторы",
        "Polling stopped" => "Повторы остановлены",
        "Proxy and TLS" => "Прокси и TLS",
        "Save to variable" => "Записать в переменную",
        "Generate code" => "Сгенерировать код",
        "Copy cURL" => "Скопировать cURL",
        "Copied cURL template. Check the URL path before sharing." => {
            "Шаблон cURL скопирован. Перед отправкой проверьте путь в URL."
        }
        "Open a request first" => "Сначала откройте запрос",
        "Delete request" => "Удалить запрос",
        "Close draft" => "Закрыть черновик",
        "Pin tab" => "Закрепить вкладку",
        "Unpin tab" => "Открепить вкладку",
        "Add to favorites" => "Добавить в избранное",
        "Remove from favorites" => "Убрать из избранного",
        "Added to favorites" => "Добавлено в избранное",
        "Removed from favorites" => "Убрано из избранного",
        "HTTP requests only" => "Только для HTTP-запросов",
        "Save the request first" => "Сначала сохраните запрос",
        "Select an environment first" => "Сначала выберите окружение",
        "Polling is available for GET, HEAD and OPTIONS" => {
            "Повторы доступны для GET, HEAD и OPTIONS"
        }
        "Folder actions" => "Действия с папкой",
        "New subfolder" => "Новая подпапка",
        "Rename folder" => "Переименовать папку",
        "Delete empty folder…" => "Удалить пустую папку…",
        "Request defaults…" => "Настройки запросов…",
        "New environment…" => "Новое окружение…",
        "New workspace…" => "Новое пространство…",
        "All commands" => "Все команды",
        "Defaults" => "По умолчанию",
        "All workspaces" => "Все пространства",
        "Loading workspace…" => "Загрузка пространства…",
        "Could not load request details" => "Не удалось загрузить данные запроса",
        "Could not load workspace" => "Не удалось загрузить пространство",
        "Workspace switch cancelled" => "Переход отменён",
        "✓ On" => "✓ Вкл",
        "Off" => "Выкл",
        "Close  Esc" => "Закрыть  Esc",
        "Unsaved" => "Есть изменения",
        "Params" => "Параметры",
        "Headers" => "Заголовки",
        "Body" => "Тело",
        "Body type" => "Тип тела запроса",
        "Edit as GraphQL POST" => "Открыть редактор GraphQL и выбрать POST",
        "Show JSON body" => "Показать тело JSON",
        "Load schema" => "Загрузить схему",
        "Field or path, e.g. user.na" => "Поле или путь, например user.na",
        "Insert field" => "Вставить поле",
        "Operation" => "Запрос",
        "Variables" => "Переменные",
        "Choose POST for GraphQL" => "Для GraphQL выберите POST",
        "Enter a GraphQL query" => "Введите запрос GraphQL",
        "Variables must be a JSON object" => "Укажите переменные в объекте JSON",
        "No schema fields found" => "Поля схемы не найдены",
        "Use an empty body or a GraphQL JSON object" => {
            "Нужно пустое тело или объект JSON с запросом GraphQL"
        }
        "None" => "Нет",
        "Form" => "Форма",
        "Binary" => "Файл",
        "Auth" => "Доступ",
        "Timeline" => "Время",
        "Ctrl+F to find" => "Поиск Ctrl+F",
        "Click a branch to expand" => "Нажмите на ветку, чтобы раскрыть",
        "Tree" => "Дерево",
        "Image" => "Картинка",
        "Pretty" => "Формат",
        "Raw" => "Исходник",
        "Matches" => "Найдено",
        "No matching items" => "Совпадений нет",
        "Type to filter…" => "Поиск…",
        "Send a request to see its response." => "Отправь запрос, чтобы увидеть ответ.",
        "Response" => "Ответ",
        "Sending request" => "Отправка запроса",
        "Request stopped" => "Запрос остановлен",
        "No closed requests to restore" => "Нет закрытых запросов",
        "↑ ↓  Select      Enter  Open      Esc  Close" => {
            "↑ ↓  Выбор      Enter  Открыть      Esc  Закрыть"
        }
        _ => text,
    }
}
