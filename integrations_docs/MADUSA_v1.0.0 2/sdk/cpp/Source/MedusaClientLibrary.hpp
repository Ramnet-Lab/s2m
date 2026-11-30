/**
 * SDKClient Version 1.0.0
 * @file MedusaClientLibrary.hpp
 * @brief Medusa 3 Client SDK: REST and WebSocket integration layers plus demo helpers. This header is installed/exposed as part of the library's public API.
 *
 * Provides:
 *  - Util: helpers for configuration (.env), parsing, and scheduling delayed calls.
 *  - BaseHttpClient: thin wrapper around cpp-httplib for REST operations with default headers.
 *  - WebSocketClient: lifecycle-safe WebSocket++ client with subscribe/send and graceful close.
 *  - MedusaServices: high-level API combining HTTP and WS for health, tracks, devices, consumers.
 *
 * Dependencies:
 *  - cpp-httplib (HTTP/S), WebSocket++ (WS/WSS), nlohmann::json (JSON).
 *  - Requires environment variables loaded via .env (.env keys: API_HOST, PORT, JWT_TOKEN, SAMPLE_CATEGORY).
 *
 * Threading model:
 *  - WebSocketClient owns its endpoint and IO thread. Callbacks are invoked on the Asio thread.
 *  - MedusaServices installs dispatch handlers on WebSocketClient and remains single-owner.
 *
 * Error handling:
 *  - HTTP methods return response bodies or "Error: ..." strings; callers should check prefixes.
 *  - WS client routes transport errors via on_error_ callbacks; JSON parse errors are reported similarly.
 */

#ifndef MEDUSACLIENTLIBRARY_HPP
#define MEDUSACLIENTLIBRARY_HPP
// #define CPPHTTPLIB_OPENSSL_SUPPORT
#ifndef _WEBSOCKETPP_CPP11_RANDOM_DEVICE_
#define _WEBSOCKETPP_CPP11_RANDOM_DEVICE_ // use <random> instead of Boost.Random
#endif
#ifndef _WEBSOCKETPP_CPP11_SYSTEM_ERROR_
#define _WEBSOCKETPP_CPP11_SYSTEM_ERROR_ // use <system_error> instead of Boost.System
#endif
#ifndef _WEBSOCKETPP_CPP11_CHRONO_
#define _WEBSOCKETPP_CPP11_CHRONO_ // use <chrono> instead of Boost.Chrono
#endif
#ifndef _WEBSOCKETPP_CPP11_MEMORY_
#define _WEBSOCKETPP_CPP11_MEMORY_ // use <memory> (some headers check this)
#endif
#ifndef _WEBSOCKETPP_CPP11_TYPE_TRAITS_
#define _WEBSOCKETPP_CPP11_TYPE_TRAITS_ // use <type_traits> (fixes aligned_storage error)
#endif
#ifndef _WEBSOCKETPP_CPP11_FUNCTIONAL_
#define _WEBSOCKETPP_CPP11_FUNCTIONAL_ // use <functional> (avoids boost/function in some paths)
#endif
#ifndef _WEBSOCKETPP_CPP11_INTERNAL_
#define _WEBSOCKETPP_CPP11_INTERNAL_
#endif
#ifndef ASIO_STANDALONE
#define ASIO_STANDALONE
#endif

#pragma once

// Standard Libs
#include <string>
#include <map>
#include <set>
#include <vector>
#include <fstream>
#include <sstream>
#include <iostream>
#include <cstdlib>
#include <thread>
#include <memory>
#include <chrono>
#include <atomic>
#include <future>
#include <filesystem>
#include <mutex>
#include <condition_variable>

// HttpLibCpp
#include <httplib/httplib.h> // resolves via -I sdk/cpp/third_party
#include <json/json.hpp>

// WebSocket++
#include <websocketpp/config/asio_no_tls_client.hpp>
// #include <websocketpp/config/asio_client.hpp>
#include <websocketpp/client.hpp>

// STDUUID
#include "uuid/uuid_v4.h"

// Medusa 3 SDK Dependencies
#include "TestMessageSource.hpp"

namespace MedusaClientLibrary
{
    class Logger
    {
    public:
        enum class Level
        {
            Debug,
            Info,
            Warning,
            Error
        };
        enum class Output
        {
            None,
            Console,
            File,
            Custom
        };
        struct LogEntry
        {
            std::chrono::system_clock::time_point timestamp;
            Level level;
            std::string file;
            int line;
            std::string message;
        };

        /*Custom Handler function definition*/
        using LogHandler = std::function<void(const LogEntry &)>;

        /*Singleton Access to logger instance, along with proteection from copying to multiple instances*/
        static Logger &instance()
        {
            static Logger logger;
            return logger;
        }
        Logger(const Logger &) = delete;
        Logger &operator=(const Logger &) = delete;

        /*
         * -----------------------------------------------------------------------------------------------
         * Configure the logger at MedusaClientServices Startup, using the env file and env_vars variable
         * -----------------------------------------------------------------------------------------------
         */

        /**
         *   Intelligent defaults when configuration does not exist in files.
         */

        static constexpr int DEFAULT_LOG_FLUSH_INTERVAL = 5;
        static constexpr size_t DEFAULT_LOG_BUFFER_SIZE = 2000;
        static constexpr Level DEFAULT_LOG_MIN_LEVEL = Level::Info;
        static constexpr Output DEFAULT_LOG_OUTPUT_MODE = Output::Console;
        static constexpr const char *LEVEL_NAMES[] = {"debug", "info", "warn", "error"};
        static constexpr const char *OUTPUT_NAMES[] = {"none", "console", "file", "custom"};

        void configure(const std::map<std::string, std::string> &envVars)
        {

            std::string level = getValue(envVars, "MEDUSA_LOG_LEVEL");
            if (!level.empty())
            {
                setMinimumLogLevel(parseLogLevel(level));
            }

            std::string mode = getValue(envVars, "MEDUSA_LOG_OUTPUT");
            if (!mode.empty())
            {
                if (mode == "none")
                    setOutputMode(Output::None);
                else if (mode == "console")
                    setOutputMode(Output::Console);
                else if (mode == "file")
                    setOutputMode(Output::File);
                else if (mode == "custom")
                    setOutputMode(Output::Custom);
            }

            std::string filePath = getValue(envVars, "MEDUSA_LOG_FILE");
            if (!filePath.empty())
            {
                setLogFile(filePath);
            }

            std::string bufferSize = getValue(envVars, "MEDUSA_LOG_BUFFER_SIZE");
            if (!bufferSize.empty())
            {
                try
                {
                    setBufferSize(std::stoul(bufferSize));
                }
                catch (...)
                { /*Do nothing, keep the default on conversion error */
                }
            }

            std::string periodicFlushStr = getValue(envVars, "MEDUSA_LOG_PERIDOC_FLUSH");
            std::string periodcFlushIntervelStr = getValue(envVars, "MEDUSA_LOG_FLUSH_INTERVAL");
            if (!periodicFlushStr.empty())
            {
                if (periodicFlushStr == "TRUE" || periodicFlushStr == "true" || periodicFlushStr == "1")
                {
                    int interval = DEFAULT_LOG_FLUSH_INTERVAL;
                    if (!periodcFlushIntervelStr.empty())
                    {
                        try
                        {
                            interval = std::stoi(periodcFlushIntervelStr);
                        }
                        catch (...)
                        { /*Do nothing, keep the default on conversion error */
                        }
                    }
                    enablePeriodicFlush(interval);
                }
            }
        }

        /**
         *   Set the minimum log level (Logs below this level are ignored)
         */
        void setMinimumLogLevel(Level l)
        {
            std::lock_guard<std::mutex> lock(mutex_);
            minimumLogLevel_ = l;
        }

        /**
         *  Set output Mode
         */
        void setOutputMode(Output mode)
        {
            std::lock_guard<std::mutex> lock(mutex_);
            outputMode_ = mode;

            /*Force periodic flush when user does not enable periodic flush in File Mode. This is to avoid loosing logs when program crashes */
            if (mode == Output::File && !flushThreadRunning_)
            {
                enablePeriodicFlush(flushInterval_);
            }
        }

        /**
         * Set log file path, closes existing and then attempt to open the set new one
         */
        void setLogFile(const std::string &filePath)
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (logFile_.is_open())
            {
                logFile_.close();
            }
            logFilePath_ = filePath;
            logFile_.open(filePath, std::ios::out | std::ios::app);
            if (!logFile_.is_open())
            {
                std::cerr << "[MedusaSDK][warn] failed to open log file: " << filePath << std::endl;
            }
        }

        /**
         * Set maximum buffer size. If set midway, to cut size then remove entires from front
         */
        void setBufferSize(size_t size)
        {
            std::lock_guard<std::mutex> lock(mutex_);
            maximumBufferSize_ = size;
            while (pendingEntries_.size() > maximumBufferSize_)
            {
                pendingEntries_.erase(pendingEntries_.begin());
            }
        }

        /**
         *   Set custom Handler, for Output Custome mode
         *   Works for integrating into main programs Logging mechanism
         */
        void setLogHandler(LogHandler h)
        {
            std::lock_guard<std::mutex> lock(mutex_);
            customHandler_ = h ? std::move(h) : [](const LogEntry &) {};
        }

        /**
         *   Close the Log file
         */
        void closeLogFile()
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (logFile_.is_open())
            {
                logFile_.close();
            }
        }

        std::string getLogConfigInfo()
        {
            std::lock_guard<std::mutex> lock(mutex_);
            std::ostringstream oss;

            oss << "MedusaSdk Logger configuration:\n"
                << "    Minimum Level  : " << LEVEL_NAMES[static_cast<int>(minimumLogLevel_)] << "\n"
                << "    Output Mode    : " << OUTPUT_NAMES[static_cast<int>(outputMode_)] << "\n"
                << "    Periodic Flush : " << (flushThreadRunning_ ? "enabled" : "disabled") << "\n";

            if (flushThreadRunning_)
                oss << "    Flush Interval :" << flushInterval_ << "s\n";
            if (outputMode_ == Output::File)
                oss << "    Log File       :" << logFilePath_ << "\n";

            oss << "    Buffer Size    : " << maximumBufferSize_ << "\n"
                << "    Pending Entries: " << pendingEntries_.size() << "\n";

            return oss.str();
        }

        /**
         *-------------------------------------------------------------------------------------------
         *   Periodic Flush Control
         * ------------------------------------------------------------------------------------------
         */

        void enablePeriodicFlush(const int intervalSeconds = DEFAULT_LOG_FLUSH_INTERVAL)
        {
            if (flushThreadRunning_)
                return;

            flushInterval_ = intervalSeconds;
            flushThreadRunning_ = true;

            flushThread_ = std::thread([this]()
                                       {
                while (flushThreadRunning_) {
                    std::unique_lock<std::mutex> lock(flushMutex_);
                    flushCondition_.wait_for(lock,
                        std::chrono::seconds(flushInterval_),
                        [this]() {return !flushThreadRunning_.load(); }
                    );
                    if (flushThreadRunning_) flush();
                } });
        }

        void disablePeriodicFlush()
        {
            if (!flushThreadRunning_)
                return;
            {
                std::lock_guard<std::mutex> lock(flushMutex_);
                flushThreadRunning_ = false;
            }
            flushCondition_.notify_one();
            if (flushThread_.joinable())
                flushThread_.join();
            flush();
        }

        /**
         *-------------------------------------------------------------------------------------------
         *   Loggging Methods and formatters
         * ------------------------------------------------------------------------------------------
         */

        /**
         *   Constuct a log entry and push to buffer, check size of buffer and flush to sink
         */
        void log(Level lvl, const char *file, int line, const std::string &msg)
        {
            if (static_cast<int>(lvl) < static_cast<int>(minimumLogLevel_))
            {
                return;
            }
            if (outputMode_ == Output::None)
            {
                return;
            }

            LogEntry entry{
                std::chrono::system_clock::now(),
                lvl,
                extractFileName(file),
                line,
                msg};

            if (lvl >= Level::Warning || outputMode_ == Output::Console || outputMode_ == Output::Custom)
            {
                flushEntry(entry); // Flush an entry, avoiding the buffer in case or Warning or error; Also when sink is either console or none
            }
            else
            {
                std::lock_guard<std::mutex> lock(mutex_);
                pendingEntries_.push_back(entry);
                while (pendingEntries_.size() > maximumBufferSize_)
                {
                    pendingEntries_.erase(pendingEntries_.begin()); // This is to handle edge cases where buffer can grow unlimited
                }
            }
        }

        void flush()
        {
            std::vector<LogEntry> toFlush;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                toFlush.swap(pendingEntries_);
            }

            for (const auto &entry : toFlush)
            {
                flushEntry(entry);
            }

            std::lock_guard<std::mutex> lock(mutex_);
            if (logFile_.is_open())
            {
                logFile_.flush();
            }
        }

        /**
         *   Format a log Entry to String, called before flushing an entry
         */
        std::string formattedEntry(const LogEntry &entry)
        {
            std::ostringstream oss;
            auto timeT = std::chrono::system_clock::to_time_t(entry.timestamp);
            auto ms = std::chrono::duration_cast<std::chrono::microseconds>(entry.timestamp.time_since_epoch()) % 1000;
            std::tm tm{};

#ifdef _WIN32
            localtime_s(&tm, &timeT);
#else
            localtime_r(&timeT, &tm);
#endif
            oss << "[" << std::put_time(&tm, "%Y-%m-%d %H:%ML%S")
                << "." << std::setfill('0') << std::setw(3) << ms.count() << "]";
            oss << "[MedusaSDK]";
            oss << "[" << LEVEL_NAMES[static_cast<int>(entry.level)] << "]";
            if (!entry.file.empty())
            {
                oss << "[" << entry.file << ":" << entry.line << "] ";
            }
            oss << entry.message;
            return oss.str();
        }

    private:
        /**
         *   Private constructor for singleton and its destructor
         */
        Logger()
            : minimumLogLevel_(DEFAULT_LOG_MIN_LEVEL), outputMode_(DEFAULT_LOG_OUTPUT_MODE), flushInterval_(DEFAULT_LOG_FLUSH_INTERVAL), maximumBufferSize_(DEFAULT_LOG_BUFFER_SIZE)
        {
        }

        /*
         * Upon destruction, stop background flush thread, perfrom final flush and close open files if any
         */
        ~Logger()
        {
            disablePeriodicFlush();
            flush();
            if (logFile_.is_open())
            {
                logFile_.close();
            }
        }

        /*
         * Safely get a value from env vars Map
         */
        static std::string getValue(const std::map<std::string, std::string> &envVars, const std::string &key)
        {
            auto it = envVars.find(key);
            return (it != envVars.end()) ? it->second : "";
        }

        /*
         * Parse log Level from String to enum, defaults to Info level
         */
        Level parseLogLevel(const std::string &str)
        {
            if (str == "DEBUG" || str == "debug" || str == "Debug")
                return Level::Debug;
            if (str == "INFO" || str == "info" || str == "Info")
                return Level::Info;
            if (str == "WARNING" || str == "warning" || str == "Warning")
                return Level::Warning;
            if (str == "ERROR" || str == "error" || str == "Error")
                return Level::Error;
            return DEFAULT_LOG_MIN_LEVEL;
        }

        /**
         * Safely extract filePath for logging to file, used from entry
         */
        std::string extractFileName(const char *path)
        {
            std::string fullPath(path);
            size_t lastSlash = fullPath.find_last_of("/\\");
            if (lastSlash != std::string::npos)
            {
                return fullPath.substr(lastSlash + 1);
            }
            return fullPath;
        }

        void flushEntry(const LogEntry &entry)
        {
            std::string formatted = formattedEntry(entry);
            std::lock_guard<std::mutex> lock(mutex_);
            switch (outputMode_)
            {
            case Output::Console:
                if (entry.level >= Level::Warning)
                {
                    std::cerr << formatted << std::endl;
                }
                else
                {
                    std::cout << formatted << std::endl;
                }
                break;

            case Output::File:
                if (logFile_.is_open())
                {
                    logFile_ << formatted << "\n";
                    if (entry.level >= Level::Error)
                    {
                        logFile_.flush();
                    }
                }
                break;

            case Output::Custom:
                if (customHandler_)
                    customHandler_(entry);
                break;

            case Output::None:
                break; /*Unreachable case, exists for completeness and readability*/
            }
        }

        /* Logger related variables and controls*/
        mutable std::mutex mutex_;
        Level minimumLogLevel_;
        Output outputMode_;
        size_t maximumBufferSize_;
        std::string logFilePath_;
        std::ofstream logFile_;
        std::vector<LogEntry> pendingEntries_;
        LogHandler customHandler_;

        /* Flush related variables and controls */
        std::thread flushThread_;
        std::mutex flushMutex_;
        std::condition_variable flushCondition_;
        std::atomic<bool> flushThreadRunning_{false};
        int flushInterval_;
    };

    /**
     *-----------------------------------------------------------------------------------------------------
     * Logging Macros, defined after logger, before other classes
     * ----------------------------------------------------------------------------------------------------
     */

#define MEDUSA_LOG(level, msg) MedusaClientLibrary::Logger::instance().log(level, __FILE__, __LINE__, msg)
#define MEDUSA_DEBUG(msg) MEDUSA_LOG(MedusaClientLibrary::Logger::Level::Debug, msg)
#define MEDUSA_INFO(msg) MEDUSA_LOG(MedusaClientLibrary::Logger::Level::Info, msg)
#define MEDUSA_WARN(msg) MEDUSA_LOG(MedusaClientLibrary::Logger::Level::Warning, msg)
#define MEDUSA_ERROR(msg) MEDUSA_LOG(MedusaClientLibrary::Logger::Level::Error, msg)

    class Util
    {
    public:
        /**
         * @brief Load KEY=VALUE pairs from a simple .env file into env_vars.
         * @param filename Path to the .env file.
         * @param env_vars Output map populated with trimmed keys and values.
         * @note In the input file, Lines starting with '#' are treated as comments.
         */
        static void loadEnvFile(const std::string &filename, std::map<std::string, std::string> &env_vars)
        {
            std::ifstream file(filename);
            if (!file.is_open())
            {
                MEDUSA_INFO("current working directory : " + std::filesystem::current_path().string());
                MEDUSA_ERROR("could not open .env file: " + filename);
                return;
            }

            std::string line;
            while (std::getline(file, line))
            {
                // Skip comments and empty lines
                if (line.empty() || line[0] == '#')
                {
                    continue;
                }

                size_t eq_pos = line.find('=');
                if (eq_pos != std::string::npos)
                {
                    std::string key = line.substr(0, eq_pos);
                    std::string value = line.substr(eq_pos + 1);

                    // Trim whitespace from key and value (optional)
                    // You might need a more robust trimming function for real-world use
                    key.erase(0, key.find_first_not_of(" \t\n\r\f\v"));
                    key.erase(key.find_last_not_of(" \t\n\r\f\v") + 1);
                    value.erase(0, value.find_first_not_of(" \t\n\r\f\v"));
                    value.erase(value.find_last_not_of(" \t\n\r\f\v") + 1);

                    env_vars[key] = value;
                    // Optionally, set as actual environment variable
                    // std::string env_string = key + "=" + value;
                    // putenv(const_cast<char*>(env_string.c_str()));
                }
            }
            MEDUSA_INFO("Env File Read Successfully");
            file.close();
        }

        /**
         * @brief Convert "true"/"false" (case-sensitive with std::boolalpha) to bool.
         * @param str Expected to be "true" or "false".
         * @return false on parse failure (and logs an error).
         * @warning If you need case-insensitive or "1"/"0" support, extend this method.
         */
        static bool convertStringToBool(const std::string &str)
        {
            std::istringstream is(str);
            bool b;
            // Use std::boolalpha to read "true" or "false" strings
            is >> std::boolalpha >> b;

            if (is.fail())
            {
                MEDUSA_ERROR("invalid boolean string input");
                return false;
            }
            return b;
        }

        /**
         * @brief Convert strings such as "15" to integers.
         * @param str String that's expected to contain an integer, eg "103".
         * @return 0 on parse failure (and logs an error), otherwise, return the integer.
         */
        static int convertStringToInt(const std::string &str)
        {
            if (!Util::isNumeric(str))
            {
                return 0;
            }

            int int_value = 0;

            try
            {
                int_value = std::stoi(str);
            }
            catch (const std::invalid_argument &e)
            {
                MEDUSA_ERROR(std::string("Invalid argument: ") + e.what() + std::string(". Value was: ") + str);
            }
            catch (const std::out_of_range &e)
            {
                MEDUSA_ERROR(std::string("Out of range: ") + e.what() + std::string(". Value was: ") + str);
            }
            catch (const std::exception &e)
            {
                MEDUSA_ERROR(std::string("Other error: ") + e.what());
            }

            return int_value;
        }

        /**
         * @brief Return true if the passed-in string only contains an integer.
         * @param str String to test.
         * @return true if the string contains only an integer, possibly preceded by '+' or '-'. Otherwise false.
         */
        static bool isNumeric(const std::string &str)
        {
            if (str.empty() || (!isdigit(str[0]) && str[0] != '-' && str[0] != '+'))
                return false;
            for (size_t i = 1; i < str.length(); ++i)
            {
                if (!isdigit(str[i]))
                    return false;
            }
            return true;
        }

        /**
         * @brief Call the passed-in function after the passed in delay.
         *
         * @param seconds Time to delay the function call (seconds)
         * @param func Function to call after the delay.
         */
        static void callAfterDelay(int seconds, std::function<void()> func)
        {
            std::thread([=]()
                        {
                std::this_thread::sleep_for(std::chrono::seconds(seconds));
                func(); })
                .detach();
        }

        /**
         * @brief Takes a Generated UUID V4 String and
         * removes any escape characters as well as formats it to look like a valid GUID for
         * the Medusa Client Manager
         *
         * @param uuid
         * @return Formatted UUID V4 as String
         */
        static std::string formatUuidStr(std::string uuid)
        {
            uuid.erase(std::remove(uuid.begin(), uuid.end(), '-'), uuid.end());

            uuid.insert(8, "-");
            uuid.insert(13, "-");
            uuid.insert(18, "-");
            uuid.insert(23, "-");

            uuid.erase(std::remove(uuid.begin(), uuid.end(), '\0'), uuid.end());

            // Add M3 tag to replace removed characters
            if (uuid.length() == 34)
            {
                uuid = uuid + "c3";
            }

            return uuid;
        }

        /**
         * @brief Generate a 32 bit UUID String
         *
         * @return Formatted UUID V4 as String
         */
        static std::string generateUUID_V4()
        {
            UUIDv4::UUIDGenerator<std::mt19937_64> uuidGenerator;
            UUIDv4::UUID uuid = uuidGenerator.getUUID();

            std::string uuid_as_str = formatUuidStr(uuid.str());

            return uuid_as_str;
        }
    };

    /**
     * @class BaseHttpClient
     * @brief Thin wrapper over cpp-httplib Client to centralize timeouts, headers, and basic REST calls.
     *
     * Usage:
     *  - Construct with host and port.
     *  - Set access token and default headers before making requests.
     *  - Use makeGet/Put/Post/Patch/Delete to perform calls; success returns response body.
     *
     * Error contract:
     *  - On non-2xx status codes, returns a string starting with "Error: HTTP Status <code>".
     *  - On transport errors (connect/read/write), returns a string starting with "Error: <reason>".
     *  - Callers should check the prefix or parse HTTP status separately if needed.
     *
     * @note Return type is a string; callers should parse/validate JSON bodies and handle "Error:" prefixes.
     */
    class BaseHttpClient
    {
    private:
        std::string token_;        ///< JWT token for connecting to the Client Manager.
        httplib::Headers headers_; ///< Headers attached to HTTP messages
        httplib::Client client_;   ///< HTTP client used to receive and transmit messages
        // httplib::SSLClient ssl_client;

        /**
         * @brief Test whether the response code from the server indicates success
         *
         * @param status Integer indicating a response code from a server
         * @return true If the response code is in the 2xx range
         * @return false If the response code is other than 2xx
         */
        static bool isSuccessStatus(int status)
        {
            return status >= 200 && status < 300;
        }

    public:
        // Default Constructor
        BaseHttpClient() : client_("localhost", 80)
        {
            client_.set_connection_timeout(10);
            client_.set_read_timeout(10, 0);
            client_.set_write_timeout(10, 0);
            client_.set_follow_location(true); ///< Follow redirects if set to true

            // client_.set_keep_alive(false);
        }

        /**
         * @brief Construct with host:port and default timeouts.
         * @param host_address Server host (e.g., "localhost" or "api.company.com").
         * @param port Server port (80, 443, etc.).
         * @param connection_timeout Seconds to connect; default 10.
         * @param read_timeout Seconds to read; default 5.
         * @param write_timeout Seconds to write; default 5.
         */
        BaseHttpClient(const std::string &host_address, int port, int connection_timeout = 10, int read_timeout = 5, int write_timeout = 5) : client_(host_address, port)
        {
            client_.set_connection_timeout(connection_timeout);
            client_.set_read_timeout(read_timeout, 0);
            client_.set_write_timeout(write_timeout, 0);
            client_.set_follow_location(true); // Follow redirects
        }

        /********Setters and Getters**************** */
        /**
         * @brief Set JWT bearer token; does not send until setDefaultHeaders() or setRequestHeaders().
         * @param token Bearer token string without the "Bearer " prefix.
         */
        void setAccessToken(std::string token)
        {
            this->token_ = std::move(token);
        }

        /**
         * @brief Install default headers including Accept and Authorization.
         * @post Subsequent requests will include installed headers.
         */
        void setDefaultHeaders()
        {
            this->headers_.insert({"Accept", "*/*"});
            this->headers_.insert({"Authorization", "Bearer " + this->token_});
            client_.set_default_headers(headers_);
        }

        /**
         * @brief Replace default headers entirely with the provided set.
         * @param headers Headers to set for subsequent requests.
         */
        void setRequestHeaders(const httplib::Headers &headers)
        {
            this->headers_ = headers;
            client_.set_default_headers(headers_);
        }

        /**
         * @brief Get the Host Address object
         *
         * @return std::string The host url as a string
         */
        std::string getHostAddress() const
        {
            return client_.host();
        }

        /**
         * @brief Get the Host Port object
         *
         * @return int The host port as an integer
         */
        int getHostPort() const
        {
            return client_.port();
        }

        /**
         * @brief Get the Headers object
         *
         * @return httplib::Headers The Headers object that's currently being used.
         */
        httplib::Headers getHeaders()
        {
            return this->headers_;
        }
        /********End Setters and Getters**************** */
        /********REST methods**************** */
        /**
         * @brief Perform a GET request.
         * @param resource_path Path including query (e.g., "/api/v1/health").
         * @return Response body on 2xx; "Error: ..." otherwise.
         */
        auto makeGetRequest(const std::string &resource_path)
        {
            if (auto res = client_.Get(resource_path.c_str(), this->headers_))
            {
                if (isSuccessStatus(res->status))
                {
                    return res->body;
                }
                else
                {
                    return "Error: HTTP Status " + std::to_string(res->status);
                }
            }
            else
            {
                auto err = res.error();
                return "Error: " + httplib::to_string(err);
            }
        }

        /**
         * @brief Make a PUT request with the specified body and content type
         *
         * @param resource_path Path including query (e.g., "/api/v1/health").
         * @param body  message body to be PUT to the server
         * @param content_type  Message body data type, such as "application/json"
         * @return auto the body of the response from the server
         */
        auto makePutRequest(const std::string &resource_path, const std::string &body, const std::string &content_type)
        {
            if (auto res = client_.Put(resource_path.c_str(), this->headers_, body, content_type.c_str()))
            {
                if (isSuccessStatus(res->status))
                {
                    return res->body;
                }
                else
                {
                    MEDUSA_DEBUG(res->body);
                    return "Error: HTTP Status " + std::to_string(res->status);
                }
            }
            else
            {
                auto err = res.error();
                return "Error: " + httplib::to_string(err);
            }
        }

        /**
         * @brief Make a POST request with the specified body and content type
         *
         * @param resource_path Path including query (e.g., "/api/v1/health").
         * @param body  message body to be POSTed to the server
         * @param content_type  Message body data type, such as "application/json"
         * @return auto the body of the response from the server
         */
        auto makePostRequest(const std::string &resource_path, const std::string &body, const std::string &content_type)
        {
            if (auto res = client_.Post(resource_path.c_str(), this->headers_, body, content_type.c_str()))
            {
                if (isSuccessStatus(res->status))
                {
                    return res->body;
                }
                else
                {
                    MEDUSA_DEBUG(res->body);
                    return "Error: HTTP Status " + std::to_string(res->status);
                }
            }
            else
            {
                auto err = res.error();
                return "Error: " + httplib::to_string(err);
            }
        }

        /**
         * @brief Make a PATCH request with the specified body and content type
         *
         * @param resource_path Path including query (e.g., "/api/v1/health").
         * @param body  message body to be PATCHed on the server
         * @param content_type  Message body data type, such as "application/json"
         * @return auto the body of the response from the server
         */
        auto makePatchRequest(const std::string &resource_path, const std::string &body, const std::string &content_type)
        {
            if (auto res = client_.Patch(resource_path.c_str(), this->headers_, body, content_type.c_str()))
            {
                if (isSuccessStatus(res->status))
                {
                    return res->body;
                }
                else
                {
                    MEDUSA_DEBUG(res->body);
                    return "Error: HTTP Status " + std::to_string(res->status);
                }
            }
            else
            {
                auto err = res.error();
                return "Error: " + httplib::to_string(err);
            }
        }

        /**
         * @brief Make a DELETE request on the specified path
         *
         * @param resource_path Path including query (e.g., "/api/v1/health").
         * @return auto an Httplib::Result indicating whether the delete was successful
         */
        auto makeDeleteRequest(const std::string &resource_path)
        {
            // Send the DELETE request
            auto res = client_.Delete(resource_path.c_str(), this->headers_);

            if (res && isSuccessStatus(res->status))
            {
                MEDUSA_INFO("Resource deleted successfully!");
            }
            else
            {
                // Handle potential errors
                MEDUSA_ERROR("Failed to delete the resource.!");
                if (res)
                {
                    MEDUSA_ERROR("Status Code: " + res->status);
                    MEDUSA_ERROR("Response Body: " + res->body);
                }
                else
                {
                    MEDUSA_ERROR("Failed to connect or receive a response.");
                }
            }
        }
        /********End REST methods**************** */
    };

    /**
     * @class WebSocketClient
     * @brief Lifecycle-managed WebSocket++ client for text frames and subscription replay.
     *
     * Responsibilities:
     *  - Connect to ws:// or wss:// endpoints with optional headers (e.g., Authorization).
     *  - Send text frames, subscribe/unsubscribe topics (idempotent client-side).
     *  - Invoke user callbacks on message/error; replay desired subscriptions on reconnect.
     *  - Gracefully close with a bounded wait for the server’s close handshake; stop I/O thread safely.
     *
     * Thread-safety:
     *  - Public methods are safe to call from the main thread; internal synchronization uses atomics and a mutex.
     *  - Callbacks execute on the Asio I/O thread.
     *
     * Lifetime:
     *  - The destructor attempts a best-effort graceful shutdown if still open; otherwise stops and joins the thread.
     *  - Do not reuse an instance after close(); construct a new instance for a new connection.
     */
    class WebSocketClient
    {
    private:
        // WebSocket++ Client endpoint configured for Asio (no TLS in this build).
        typedef websocketpp::client<websocketpp::config::asio_client> client_t;

        client_t client_;                 ///< WebSocket++ endpoint (Asio-based).
        websocketpp::connection_hdl hdl_; ///< Active connection handle; set on open.
        std::thread runner_;              ///< I/O thread running client_.run().

        std::map<int, std::string> messages_received_; ///< Record of payloads received.
        std::vector<std::string> init_messages_;       ///< Reserved for future initial frames. Currently unused.
        std::atomic<bool> open_;                       ///< True after open handler until close handler.
        std::atomic<bool> ssl_enabled_;                ///< Reserved; set if TLS is in use.
        int msg_count_ = 0;                            ///< Monotonic message counter for messages_received_.

        // An atomic flag to track the io loop state.
        std::atomic<bool> io_running_{false};

        // Synchronization primitives for gracefully closing the WebSocket
        std::mutex close_mtx_;                                     ///< Protects closed_prom_ lifecycle.
        std::shared_ptr<std::promise<void>> closed_prom_{nullptr}; ///< Fulfilled in on_close().
        std::atomic<bool> close_initiated_{false};                 ///< Ensures close handshake is initiated only once.

        // Hooks for user-defined callbacks
        std::function<void(const std::string &)> on_message_{nullptr}; ///< Message payload callback.
        std::function<void(const std::string &)> on_error_{nullptr};   ///< Transport or parse error callback.

        // desired subscriptions, stored as "topic|consumer"; replayed on reconnect/open.
        std::set<std::string> desired_subs_;

        // Helper to make a unique key for a subscription
        static std::string subKey(const std::string &topic, const std::string &instanceId)
        {
            return topic + "|" + instanceId;
        }

        // Helper: build a basic subscribe/unsubscribe frame
        static std::string buildSubFrame(const std::string &topic, const std::string &instanceId)
        {
            nlohmann::ordered_json subscription_frame;
            subscription_frame["topic"] = topic;
            subscription_frame["instanceId"] = instanceId;
            return subscription_frame.dump();
        }

        // Helper to derive the unsubscribe topic from a subscribe topic
        static std::string unsubscribeFromTopic(const std::string &subscribeTopic)
        {
            if (subscribeTopic.find("tracks") != std::string::npos)
                return "unsubscribe-from-tracks";
            if (subscribeTopic.find("device") != std::string::npos)
                return "unsubscribe-from-devices";
            // Fallback
            return std::string("unsubscribe-from-") + subscribeTopic;
        }

    public:
        /**
         * @brief Construct a WebSocketClient and install handlers; does not connect.
         *
         * @post The endpoint is initialized; open/fail/message/close handlers are set.
         * @note Logging is silenced by default to reduce noise; enable as needed.
         */
        WebSocketClient() : open_(false)
        {
            // Reduce logs to keep it minimal; enable as needed
            client_.clear_access_channels(websocketpp::log::alevel::all);
            client_.clear_error_channels(websocketpp::log::elevel::all);

            // Initialize Asio
            client_.init_asio();

            // Keep the io loop alive across close/open cycles (perpetual mode)
            client_.start_perpetual();

            /*
            Event handlers
            */
            client_.set_open_handler(
                [this](websocketpp::connection_hdl hdl)
                {
                    MEDUSA_DEBUG("[WS] Connecting ...");
                    this->hdl_ = hdl;
                    open_.store(true);

                    try
                    {
                        // Replay desired subscriptions on open
                        for (const auto &key : desired_subs_)
                        {
                            // key is "topic|consumer"
                            auto sep = key.find('|');
                            const std::string topic = key.substr(0, sep);
                            const std::string consumer = key.substr(sep + 1);
                            const std::string frame = buildSubFrame(topic, consumer);
                            this->client_.send(hdl, frame, websocketpp::frame::opcode::text);
                        }
                        MEDUSA_INFO("[WS] Connection Opened! Subscriptions started: " + desired_subs_.size());
                    }
                    catch (const websocketpp::exception &ex)
                    {
                        MEDUSA_ERROR(std::string("[WS] Initial send failed: ") + ex.what());

                        open_.store(false);
                        if (on_error_)
                            on_error_(std::string("Initial send failed: ") + ex.what());
                    }
                });

            client_.set_message_handler(
                [this](websocketpp::connection_hdl, client_t::message_ptr msg)
                {
                    const auto &payload = msg->get_payload();
                    MEDUSA_DEBUG("[WS] Message: " + msg->get_payload());
                    this->msg_count_++;
                    this->messages_received_.insert({this->msg_count_, payload});

                    if (on_message_)
                        on_message_(payload);
                });

            client_.set_fail_handler(
                [this](websocketpp::connection_hdl hdl)
                {
                    auto con = client_.get_con_from_hdl(hdl);
                    const std::string err = con->get_ec().message();
                    MEDUSA_ERROR("[WS] Fail: " + err);

                    auto resp = con->get_response();
                    int status = resp.get_status_code();
                    std::string statusMsg = resp.get_status_msg();
                    std::string body = resp.get_body();

                    MEDUSA_ERROR("[WS] HTTP status: " + std::to_string(status) + " " + statusMsg);
                    MEDUSA_ERROR("[WS] HTTP body: " + body);

                    // You can also inspect individual headers via the connection helper:
                    // Commonly useful for diagnosing redirects and auth challenges
                    std::string location = con->get_response_header("Location");
                    if (!location.empty())
                    {
                        MEDUSA_ERROR("[WS] Location header: " + location);
                    }
                    std::string wwwAuth = con->get_response_header("WWW-Authenticate");
                    if (!wwwAuth.empty())
                    {
                        MEDUSA_ERROR("[WS] WWW-Authenticate header: " + wwwAuth);
                    }

                    if (on_error_)
                        on_error_(err);
                });

            client_.set_close_handler(
                [this](websocketpp::connection_hdl)
                {
                    MEDUSA_INFO("[WS] Closed");
                    open_.store(false);
                    // Signal anyone waiting for the close handshake
                    // Grab the mutex and fulfill the pormise created in close() below.
                    std::shared_ptr<std::promise<void>> to_fulfill;
                    {
                        std::lock_guard<std::mutex> lk(close_mtx_);
                        to_fulfill = closed_prom_;
                        // Reset the shared_ptr to avoid stale promises between cycles
                        closed_prom_.reset();
                    }
                    if (to_fulfill)
                    {
                        try
                        {
                            to_fulfill->set_value();
                        }
                        catch (...)
                        {
                            // Already set; ignore.
                        }
                    }
                    close_initiated_.store(false);
                });
        }

        /****Setters for passing user-defined callbacks to hooks */
        void setOnMessageHandler(std::function<void(const std::string &)> cb)
        {
            on_message_ = std::move(cb);
        }

        void setOnErrorHandler(std::function<void(const std::string &)> cb)
        {
            on_error_ = std::move(cb);
        }
        /****End callback setters****************************** */

        /** Lifecycle Methods *********************************************************************/
        /**
         * @brief Connect to the given URL (ws:// or wss://), optionally adding headers.
         *
         * @param url Full WebSocket URL (e.g., "ws://host:port/api/v1/websocket/clientId").
         * @param headers Optional HTTP headers (e.g., {"Authorization", "Bearer <token>"}).
         * @return true if connection initiation succeeded (socket will be run on a background thread).
         * @return false if endpoint creation failed (handlers will have reported details).
         *
         * @thread_safety Safe to call from the main thread. Callbacks execute on the I/O thread.
         * @note If already connected, this is a no-op and returns true.
         */
        bool connect(const std::string &url, const std::map<std::string, std::string> &headers = {})
        {
            // Guard: if already connected, do not open another connection on this instance.
            if (open_.load())
            {
                MEDUSA_DEBUG("[WS] Already connected; skipping connect.");
                return true;
            }

            websocketpp::lib::error_code ec;
            auto con = client_.get_connection(url, ec);
            if (ec)
            {
                MEDUSA_ERROR("[WS] get_connection error: " + ec.message());

                if (on_error_)
                    on_error_(std::string("get_connection error: ") + ec.message());

                return false;
            }

            for (const auto &kv : headers)
            {
                con->replace_header(kv.first, kv.second);
            }

            client_.connect(con);

            // Start io thread if not currently running.
            if (!io_running_.load())
            {
                // If a previous thread object exists and has finished, join it to release resources
                if (runner_.joinable())
                {
                    try
                    {
                        runner_.join();
                    }
                    catch (...)
                    {
                    }
                }

                runner_ = std::thread([this]()
                                      {
                    try {
                        io_running_.store(true);
                        client_.run();  // stays alive due to start_perpetual unless stop() is called
                    } catch (const std::exception &e) {
                        MEDUSA_ERROR(std::string("[WS] io loop exception: ") + e.what());
                    }
                    io_running_.store(false); });
            }

            return true;
        }

        /**
         * @brief Run the client.
         *
         * This method is currently unused. Instead, client_.run is started and
         * put on a thread in the connect method above.
         *
         * @return auto
         */
        auto run()
        {
            client_.run();
        }

        /**
         * @brief Subscribe to a topic+consumer. Idempotent client-side and replayed upon reconnection.
         *
         * @param topic Server topic (e.g., "subscribe-to-tracks").
         * @param instanceId Consumer instance ID for routing
         * @param force_resubscribe If true, re-sends even if already subscribed.
         * @return true on success or if queued for replay.
         *
         * @pre Connection may be open or closed; subscriptions are recorded and replayed on open.
         */
        bool subscribe(const std::string &topic, const std::string &instanceId, bool force_resubscribe = false)
        {
            const std::string key = subKey(topic, instanceId);
            const bool inserted = desired_subs_.insert(key).second;

            // If already subscribed and not forcing a refresh, do nothing (idempotent)
            if (!inserted && !force_resubscribe)
            {
                MEDUSA_DEBUG("[WS] Already subscribed to " + key + "; skipping");
                return true;
            }

            // Build and send the subscribe frame if connected
            const std::string subscription_frame = buildSubFrame(topic, instanceId);
            if (open_.load())
            {
                websocketpp::lib::error_code ec;
                client_.send(hdl_, subscription_frame, websocketpp::frame::opcode::text, ec);
                if (ec)
                {
                    MEDUSA_ERROR("[WS] subscribe send error: " + ec.message());
                    if (on_error_)
                        on_error_(std::string("subscribe send error: ") + ec.message());
                    return false;
                }
            }
            // If not connected yet, the frame will be replayed on open
            return true;
        }

        /**
         * @brief Unsubscribe a previously desired subscription; sends frame if connected.
         *
         * @param subscribe_topic The original subscribe topic (used to derive server’s unsubscribe topic).
         * @param consumer Consumer identifier used in the original subscription.
         * @return true unless transport send error; errors reported via on_error_.
         *
         * @note If the subscription key was not present, logs a message and still attempts to send.
         */
        bool unsubscribe(const std::string &subscribe_topic, const std::string &instanceId)
        {
            const std::string key = subKey(subscribe_topic, instanceId);
            const auto erased = desired_subs_.erase(key);
            if (erased == 0)
            {
                MEDUSA_WARN("[WS] Unsubscribe requested for non-existent sub: " + key);
            }

            nlohmann::ordered_json j;
            j["topic"] = unsubscribeFromTopic(subscribe_topic);
            j["instanceId"] = instanceId;
            const std::string frame = j.dump();

            if (open_.load())
            {
                websocketpp::lib::error_code ec;
                client_.send(hdl_, frame, websocketpp::frame::opcode::text, ec);
                if (ec)
                {
                    MEDUSA_ERROR("[WS] unsubscribe send error: " + ec.message());
                    if (on_error_)
                        on_error_(std::string("unsubscribe send error: ") + ec.message());
                    return false;
                }
            }

            return true;
        }

        /*
        Send a text frame if the ws is open
        */
        bool sendTextMessage(const std::string &text)
        {
            if (!open_.load())
            {
                MEDUSA_ERROR("[WS] Not open; cannot send");
                return false;
            }

            websocketpp::lib::error_code ec;
            client_.send(hdl_, text, websocketpp::frame::opcode::text, ec);

            if (ec)
            {
                MEDUSA_ERROR("[WS] send error: " + ec.message());
                if (on_error_)
                    on_error_(std::string("send error: ") + ec.message());
                return false;
            }

            return true;
        }

        /*
        Close gracefully
        */
        void close()
        {
            if (!open_.load())
            {
                return;
            }

            // Initiate close handshake only once
            if (close_initiated_.exchange(true))
            {
                return;
            }

            // Create a promise that will be fulfilled by the function passed to on_close.
            {
                std::lock_guard<std::mutex> lk(close_mtx_);
                closed_prom_ = std::make_shared<std::promise<void>>();
            }
            auto fut = closed_prom_->get_future(); // Release the mutex and create a future from closed_prom_.

            // Validate connection handle before attempting close
            websocketpp::lib::error_code hec;
            auto con = client_.get_con_from_hdl(hdl_, hec);
            if (hec)
            {
                // Bad/expired handle; nothing to close. Return quickly.
                MEDUSA_ERROR(std::string("[WS] close: invalid handle: ") + hec.message());
                close_initiated_.store(false); // allow future closes after a new connect
                return;
            }

            // Attempt graceful close
            websocketpp::lib::error_code ec;
            client_.close(hdl_, websocketpp::close::status::normal, "client shutdown", ec);
            if (ec)
            {
                MEDUSA_ERROR("[WS] close error: " + ec.message());

                if (on_error_)
                    on_error_(std::string("close error: ") + ec.message());

                close_initiated_.store(false);
                return;
            }

            // Wait for server to reply with a close frame (bounded wait)
            // This keeps the socket from resetting before the server finishes reading.
            // If the server misbehaves, log the error and terminate the connection.
            if (fut.wait_for(std::chrono::seconds(5)) == std::future_status::timeout)
            {
                MEDUSA_ERROR("[WS] close handshake timeout; forcing transport terminate");
                websocketpp::lib::error_code tec;
                con->terminate(tec);
            }

            // Do NOT stop() or join() here; keep io loop alive for the next connect()
            // Reset so future closes can be initiated again after reconnection
            close_initiated_.store(false);
        }
        /******End Liecycle Methods************************************** */

        /***Getters and State-indicators **********/
        /*
        Get the messages that have been received so far.
        */
        std::map<int, std::string> getReceivedMessages()
        {
            return this->messages_received_;
        }

        /*
        Return true if the WebSocket connection is open.
        */
        bool isConnected()
        {
            return open_.load();
        }
        /***End Getters and State-indicators***** */

        /*
        Client Destructor
        Post the shutdown work to the Asio thread so that all endpoint
        operations occur on the same thread. Wait for it to complete.
        */
        ~WebSocketClient()
        {
            // If the I/O thread was never started, return.
            if (!runner_.joinable())
            {
                return;
            }

            try
            {
                // Best effort: if still open, attempt a graceful close.
                if (open_.load() && !close_initiated_.load())
                {
                    close();
                }

                // Immediately stop the client.
                client_.stop();

                // Stop the perpetual io loop and join the thread (final teardown)
                client_.stop_perpetual();

                if (runner_.joinable())
                {
                    runner_.join();
                }
            }
            catch (...)
            {
                // Avoid throwing here in the destructor
                try
                {
                    client_.stop();
                }
                catch (...)
                {
                }

                try
                {
                    client_.stop_perpetual();
                }
                catch (...)
                {
                }

                try
                {
                    if (runner_.joinable())
                        runner_.join();
                }
                catch (...)
                {
                }
            }
        }
    };

    /*
    Container for data from the Health endpoint.
    */
    struct HealthStatus
    {
        std::string status;
        bool nats_connected;
        std::string nats_url;
        bool jetstream_available;
        std::string timestamp;
    };

    /**
     * @class MedusaServices
     * @brief High-level façade combining REST (BaseHttpClient) and WebSocket (WebSocketClient).
     *
     * Provides:
     *  - Health and status (NATS connectivity, JetStream availability).
     *  - Tracks: post samples, query durable/ephemeral consumers via REST and WS.
     *  - Devices: post samples, query via REST and WS.
     *  - Consumer management: create and inspect consumers.
     *  - WebSocket orchestration: connect, subscribe, send, graceful close, and message dispatch.
     *
     * Environment:
     *  - Requires .env keys: API_HOST, PORT, JWT_TOKEN, SAMPLE_CATEGORY.
     *  - Port 443 implies TLS; current build uses non-TLS WebSocket++ config—adjust if enabling wss://.
     *
     * Callback handlers:
     *  - devices_handler_: Invoked for messages deemed "device" payloads (e.g., heartbeat frames).
     *  - tracks_handler_: Invoked for messages deemed "track" payloads (e.g., track arrays/objects).
     *  - ws_error_handler_: Invoked for transport-level or parse errors observed on the WS client.
     *  - generic_handler_: Invoked for frames that do not match device/track heuristics (acks, control, etc.).
     *
     * Error handling:
     *  - REST methods return strings ("Error: ..." or JSON body).
     *  - WS errors and parse failures propagate via registered onWsError callbacks.
     *
     * Threading:
     *  - WS callbacks run on the WebSocket I/O thread; keep handlers non-blocking or offload work.
     */
    class MedusaServices
    {
    private:
        // Base Clients
        BaseHttpClient httpClient_;
        WebSocketClient wsClient_;

        // Loaded Environment Variables for Config
        std::map<std::string, std::string> env_vars_;

        // Client Consumer UUID associated with Instance of Service
        std::string client_uuid_;

        // History of Subscription / Commands issued in order of most recent to least
        std::map<std::string, std::vector<std::string>> stream_action_history_;

        // Private static Service Paths Map
        static inline const std::map<std::string, std::string> SERVICE_PATHS = {
            {"HEALTH", "/api/v1/health"},
            {"TRACKS", "/api/v1/Tracks"},
            {"DEVICES", "/api/v1/devices"},
            {"COMMANDS", "/api/v1/commands"},
            {"CONSUMERS", "/api/v1/consumers"},
            {"WEBSOCKET", "/api/v1/WebSocket"}};

        // Private static Stream Topics Map
        static inline const std::map<std::string, std::string> STREAM_TOPICS = {
            {"SEND_TRACKS", "send-tracks"},
            {"SUBSCRIBE_TRACKS", "subscribe-to-tracks"},
            {"UNSUBSCRIBE_TRACKS", "unsubscribe-from-tracks"},
            {"SEND_DEVICES", "send-devices"},
            {"SUBSCRIBE_DEVICES", "subscribe-to-devices"},
            {"UNSUBSCRIBE_DEVICES", "unsubscribe-from-devices"}};

        /**
         * @brief helper to build a generic WS frame with optional payload key
         *
         * @param topic Topic (Tracks/Devices/Commands) used to labele the message
         * @param instanceId NATS consumer instance ID; Intended recipient of the message
         * @param payloadKey label for the message payload
         * @param payloadValue message payload
         * @return * std::string the newly built message
         */
        std::string buildWsMessage(const std::string &topic,
                                   const std::string &instanceId,
                                   const std::string &payloadKey,
                                   const nlohmann::json &payloadValue)
        {
            nlohmann::ordered_json msg;
            msg["topic"] = topic;
            msg["instanceId"] = instanceId;
            if (!payloadKey.empty())
            {
                // Payload value is assigned directly (array or object), not re-stringified
                msg[payloadKey] = payloadValue;
            }
            return msg.dump();
        }

        /**
         * @brief Handler for device-oriented payloads (e.g., heartbeat frames).
         *
         * @thread_safety Invoked on the WebSocket I/O thread. Avoid blocking; offload work if needed.
         * @note If nullptr (default), device messages are logged but otherwise ignored.
         * @see onDeviceData() to register; installWsDispatch() wires callbacks to the underlying WS client.
         */
        std::function<void(const nlohmann::json &)> devices_handler_{nullptr};

        /**
         * @brief Handler for track-oriented payloads.
         *
         * @thread_safety Invoked on the WebSocket I/O thread. Avoid blocking; offload work if needed.
         * @note If nullptr (default), track messages are logged but otherwise ignored.
         * @see onTrackData() to register; installWsDispatch() wires callbacks to the underlying WS client.
         */
        std::function<void(const nlohmann::json &)> tracks_handler_{nullptr};

        /**
         * @brief Handler for transport or parse errors observed by the WebSocket client or dispatcher.
         *
         * @thread_safety Invoked on the WebSocket I/O thread. Keep lightweight; avoid throwing.
         * @note If nullptr (default), errors are logged to stderr by the SDK.
         * @see onWsError() to register; installWsDispatch() wires callbacks to the underlying WS client.
         */
        std::function<void(const std::string &)> ws_error_handler_{nullptr};

        /**
         * @brief Handler for generic frames not classified as device or track payloads.
         *
         * @thread_safety Invoked on the WebSocket I/O thread. Avoid blocking; offload work if needed.
         * @note If nullptr (default), generic frames are logged but otherwise ignored.
         * @see onGeneric() to register; installWsDispatch() wires callbacks to the underlying WS client.
         */
        std::function<void(const nlohmann::json &)> generic_handler_{nullptr};

        /**
         * @brief Parse message payloads and route them to handlers
         *
         * @param std::string payload body of a received message
         */
        void dispatchWsMessage(const std::string &payload)
        {
            try
            {
                nlohmann::json message = nlohmann::json::parse(payload);

                if (message.contains("error"))
                {
                    const std::string err = message["error"].is_string() ? message["error"].get<std::string>() : message["error"].dump();
                    MEDUSA_ERROR("[WS] Error frame: " + err);
                    if (ws_error_handler_)
                        ws_error_handler_(err);
                    return;
                }

                // TODO as of 1-12-26, WebSocket messages into the client don't have fields that indicate their
                // topic, so we have to use fields that we hope are unique to each type of message, and
                // occur on all messages of that type.
                // This could cause problems as message definitions vary over time and among devices.
                // Device Messages
                if (message.contains("heartbeat"))
                {
                    if (devices_handler_)
                        // devices_handler_(message["devices"]);
                        devices_handler_(message);
                    else
                        MEDUSA_INFO("[WS] Devices received (no handler set)");
                    return;
                }

                // Track Messages
                if (message.contains("Track"))
                {
                    if (tracks_handler_)
                        // tracks_handler_(message["tracks"]);
                        tracks_handler_(message);
                    else
                        MEDUSA_INFO("[WS] Tracks received (no handler set)");
                    return;
                }

                // Acks or other generic frames
                if (generic_handler_)
                    generic_handler_(message);
                else
                    MEDUSA_DEBUG("[WS] Generic frame: " + message.dump());
            }
            catch (const std::exception &ex)
            {
                MEDUSA_ERROR(std::string("[WS] Failed to parse message: ") + ex.what());
                if (ws_error_handler_)
                    ws_error_handler_(std::string("parse error: ") + ex.what());
            }
        }

        /**
         * @brief Hook dispatchers into the underlying WebSocket client
         *
         */
        void installWsDispatch()
        {
            wsClient_.setOnMessageHandler([this](const std::string &payload)
                                          { this->dispatchWsMessage(payload); });

            wsClient_.setOnErrorHandler([this](const std::string &err)
                                        {
                                        MEDUSA_ERROR("[WS] Transport error: " + err);
                                        if (ws_error_handler_) ws_error_handler_(err); });
        }

        /**
         * @brief Inserts a new instance ID against a topic as an action identifier
         */
        void pushToStreamActionsMap(const std::string &topic, const std::string &instance_id) {
            this->stream_action_history_[topic].push_back(instance_id);
        }

    public:
        /**
         * @brief Construct services, load env, configure HTTP defaults, and install WS dispatch.
         * @throws None; missing .env keys will lead to runtime errors when used. Logs file open errors.
         */
        MedusaServices()
        {
            // Load in .env file for configuration
            Util::loadEnvFile(".env", this->env_vars_);
            Logger::instance().configure(env_vars_);

            // Generate and assign UUID for this instance
            client_uuid_ = Util::generateUUID_V4();

            // Convert the string to an integer
            int port = Util::convertStringToInt(this->env_vars_["PORT"]);

            BaseHttpClient client(this->env_vars_["API_HOST"], port);
            client.setAccessToken(this->env_vars_["JWT_TOKEN"]);
            client.setDefaultHeaders();

            httpClient_ = std::move(client);

            // Install WebSocket Message Handlers
            installWsDispatch();

            MEDUSA_INFO( " Medusa Service Instance Created. ID: " + this->client_uuid_ );
            MEDUSA_INFO(" Service host:port -> " + httpClient_.getHostAddress() + ":" + std::to_string(httpClient_.getHostPort()));
        }

        /**
         * @brief Get Medusa Services Instance Client Consumer UUID.
         *
         * @return UUID String associated with this Service Instance.
         */
        std::string getUUID()
        {
            return this->client_uuid_;
        }

        /**
         * @brief Get map of actions and associated ID's taken against stream topics
         *
         * @return Map of Topics and associated ordered instances as UUID's 
         */
        std::map<std::string, std::vector<std::string>> getStreamActionHistory() {
            return this->stream_action_history_;
        }

        /*****Health and Server Status *******************************/
        /**
         * @brief Parse health JSON into HealthStatus.
         * @param healthJson JSON string returned by getHealth().
         * @return HealthStatus with defaults on parse failure.
         * @note Logs parse errors; does not throw.
         */
        HealthStatus parseHealth(const std::string &healthJson)
        {
            HealthStatus hs;
            try
            {
                auto j = nlohmann::json::parse(healthJson);
                hs.status = j.value("status", "unknown");
                hs.nats_connected = j.value("nats_connected", false);
                hs.nats_url = j.value("nats_url", "");
                hs.jetstream_available = j.value("jetstream_available", false);
                hs.timestamp = j.value("timestamp", "");
            }
            catch (const std::exception &e)
            {
                MEDUSA_ERROR(std::string("Failed to parse health JSON ") + e.what());
            }
            return hs;
        }

        /**
         * @brief Fetch system health.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/health
         * @note Pair with parseHealth() for typed access.
         */
        auto getHealth()
        {
            MEDUSA_DEBUG("Attempting GET Request for Health ...");
            return this->httpClient_.makeGetRequest(this->SERVICE_PATHS.at("HEALTH"));
        }

        /**
         * @brief Utility to check if NATS is connected based on the health endpoint.
         * @return true if health.nats_connected is true; false otherwise.
         * @note Internally calls getHealth() then parseHealth(). Avoids throwing; treats errors as false.
         */
        bool isNATSUp()
        {
            auto health = parseHealth(getHealth());
            return health.nats_connected;
        }

        /**
         * @brief Utility to check if JetStream is available based on the health endpoint.
         * @return true if health.jetstream_available is true; false otherwise.
         * @note Internally calls getHealth() then parseHealth(). Avoids throwing; treats errors as false.
         */
        bool isJetStreamAvailable()
        {
            auto health = parseHealth(getHealth());
            return health.jetstream_available;
        }
        /*****End Health and Server Status *******************************/

        /******Tracks Services ********************************************/

        /**
         * @brief Retrieve tracks via an ephemeral (non-durable) consumer with a subject filter.
         * @param subjectFilter Subject filter (e.g., "medusa.omni.track.ui.one").
         * @param lookback Minutes to look back for messages.
         * @param limit Maximum number of messages to return.
         * @param timeout Server-side wait time in seconds for messages before responding.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/tracks/{subjectFilter}?lookbackMinutes=&limit=&timeout=
         */
        auto getEphemeralTracks(const std::string &subjectFilter, int lookback = 5, int limit = 1, int timeout = 5)
        {
            MEDUSA_DEBUG("Attempting GET Request for Ephemeral Consumer Track");
            std::string base_path = this->SERVICE_PATHS.at("TRACKS") + "/" + subjectFilter;
            std::string req_params = "?lookbackMinutes=" + std::to_string(lookback) + "&limit=" + std::to_string(limit) + "&timeout=" + std::to_string(timeout);
            std::string url = base_path + req_params;

            return this->httpClient_.makeGetRequest(url);
        }

        /**
         * @brief Retrieve tracks from a durable consumer.
         * @param stream Stream name (e.g., "medusa").
         * @param consumerName Durable consumer name.
         * @param limit Maximum number of messages to return.
         * @param timeout Server-side wait time in seconds.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/tracks?stream=&consumerName=&limit=&timeout=
         */
        auto getDurableTracks(const std::string &stream, const std::string &consumerName, int limit = 1, int timeout = 5)
        {
            MEDUSA_DEBUG("Attempting GET Request for Durable Consumer Track");
            std::string base_path = this->SERVICE_PATHS.at("TRACKS");
            std::string req_params = "?stream=" + stream + "&consumerName=" + consumerName + "&limit=" + std::to_string(limit) + "&timeout=" + std::to_string(timeout);
            std::string url = base_path + req_params;

            return this->httpClient_.makeGetRequest(url);
        }

        /**
         * @brief Post a track payload to the server.
         * @param instance_id Subject instance identifier used by the backend for routing.
         * @param category Category identifier used by the backend for routing.
         * @param body JSON payload (string) to send.
         * @param content_type Content type header (e.g., "application/json; X-Version=1.0").
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint POST /api/v1/tracks?instanceID=
         * @pre body should be valid JSON understood by the backend.
         */
        auto postTrack(const std::string &instance_id, const std::string category, const std::string &body, const std::string &content_type)
        {
            MEDUSA_DEBUG("Attempting POST Request for Track");
            std::string req_params = "?instanceID=" + instance_id + "&category=" + category;
            std::string url = this->SERVICE_PATHS.at("TRACKS") + req_params;

            return this->httpClient_.makePostRequest(url, body, content_type);
        }

        /**
         * @brief Post a sample track payload generated by the SDK.
         * @return Response body on success; "Error: ..." on failure.
         * @note Uses SAMPLE_CATEGORY from .env and version header "X-Version=1.0".
         */
        auto postSampleTrack(int key = 1)
        {
            MEDUSA_DEBUG("Injecting Sample Track");
            return this->postTrack(this->client_uuid_, this->env_vars_["SAMPLE_CATEGORY"], MedusaClientTestMessageSource::getTrackAt(key), "application/json; X-Version=1.0");
        }
        /******End Tracks Services ********************************************/

        /******Consumer Services ********************************************/

        /**
         * @brief Get details for a specific consumer.
         * @param stream Stream name.
         * @param consumer Consumer name.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/consumers/{stream}/{consumer}
         */
        auto getConsumer(const std::string &stream, const std::string &consumer)
        {
            MEDUSA_DEBUG("Attempting GET Request for Consumer Details");
            const std::string path = this->SERVICE_PATHS.at("CONSUMERS") + "/" + stream + "/" + consumer;
            return this->httpClient_.makeGetRequest(path);
        }

        /**
         * @brief Get health status for a specific consumer.
         * @param stream Stream name.
         * @param consumer Consumer name.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/consumers/{stream}/{consumer}/health
         */
        auto getConsumerHealth(const std::string &stream, const std::string &consumer)
        {
            MEDUSA_DEBUG("Attempting GET Request for Consumer Health");
            const std::string path = this->SERVICE_PATHS.at("CONSUMERS") + "/" + stream + "/" + consumer + "/health";
            return this->httpClient_.makeGetRequest(path);
        }

        /**
         * @brief Get metrics history for a consumer.
         * @param stream Stream name.
         * @param consumer Consumer name.
         * @param samples Number of historical samples to retrieve.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/consumers/{stream}/{consumer}/metrics/history?samples=
         */
        auto getConsumerMetrics(const std::string &stream, const std::string &consumer, int samples = 10)
        {
            MEDUSA_DEBUG("Attempting GET Request for Consumer Metrics");
            const std::string base_path = this->SERVICE_PATHS.at("CONSUMERS") + "/" + stream + "/" + consumer + "/metrics/history";
            const std::string req_params = "?samples=" + std::to_string(samples);
            const std::string url = base_path + req_params;

            return this->httpClient_.makeGetRequest(url);
        }

        /**
         * @brief List consumers for a given stream.
         * @param stream Stream name.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/consumers/{stream}
         */
        auto getConsumerList(const std::string &stream)
        {
            MEDUSA_DEBUG("Attempting GET Request for Consumer List");
            const std::string path = this->SERVICE_PATHS.at("CONSUMERS") + "/" + stream;
            return this->httpClient_.makeGetRequest(path);
        }

        /**
         * @brief Create a consumer (durable or ephemeral) on the given stream.
         * @param stream Stream name.
         * @param consumerName Consumer name to create.
         * @param subjectFilter Filter subject for message delivery.
         * @param durable true for durable; false for ephemeral.
         * @param policy Deliver policy (e.g., "all", "new", "last", backend-specific).
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint POST /api/v1/consumers/{stream}
         * @body { streamName, name, durable, filterSubject, deliverPolicy }
         */
        auto createConsumer(const std::string &stream, const std::string &consumerName, const std::string &subjectFilter, bool durable, const std::string &policy = "all")
        {

            MEDUSA_DEBUG("Attempting POST Request to Create Consumer");

            nlohmann::ordered_json body;

            body["streamName"] = stream;
            body["name"] = consumerName;
            body["durable"] = durable;
            body["filterSubject"] = subjectFilter;
            body["deliverPolicy"] = policy;

            std::string url = SERVICE_PATHS.at("CONSUMERS") + "/" + stream;

            return this->httpClient_.makePostRequest(url, body.dump(), "application/json; X-Version=1.0");
        }
        /******End Consumer Services ********************************************/

        /******Devices Services ********************************************/

        /**
         * @brief Retrieve all devices.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/devices
         */
        auto getDevices()
        {
            MEDUSA_DEBUG("Attempting GET Request for all Devices");
            return this->httpClient_.makeGetRequest(this->SERVICE_PATHS.at("DEVICES"));
        }

        /**
         * @brief Retrieve a device by ID.
         * @param device_id Device identifier.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/devices/{device_id}
         */
        auto getDevice(const std::string &device_id)
        {
            MEDUSA_DEBUG("Attempting GET Request for a Device");
            return this->httpClient_.makeGetRequest(this->SERVICE_PATHS.at("DEVICES") + "/" + device_id);
        }

        /**
         * @brief Retrieve devices via an ephemeral (non-durable) consumer with a subject filter.
         * @param subjectFilter Subject filter (e.g., "medusa.management.heartbeat.ui.*").
         * @param lookback Minutes to look back for messages.
         * @param limit Maximum number of messages to return.
         * @param timeout Server-side wait time in seconds.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/devices/{subjectFilter}?lookbackMinutes=&limit=&timeout=
         */
        auto getEphemeralDevices(const std::string &subjectFilter, int lookback = 5, int limit = 1, int timeout = 5)
        {
            MEDUSA_DEBUG("Attempting GET Request for Ephemeral Consumer Device");
            std::string url = this->SERVICE_PATHS.at("DEVICES") + "/" + subjectFilter + "?lookbackMinutes=" + std::to_string(lookback) + "&limit=" + std::to_string(limit) + "&timeout=" + std::to_string(timeout);
            return this->httpClient_.makeGetRequest(url);
        }

        /**
         * @brief Retrieve devices from a durable consumer.
         * @param stream Stream name.
         * @param consumerName Durable consumer name.
         * @param limit Maximum number of messages to return.
         * @param timeout Server-side wait time in seconds.
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint GET /api/v1/devices?stream=&consumerName=&limit=&timeout=
         */
        auto getDurableDevices(const std::string &stream, const std::string &consumerName, int limit = 1, int timeout = 5)
        {
            MEDUSA_DEBUG("Attempting GET Request for Durable Consumer Device");
            std::string base_path = this->SERVICE_PATHS.at("DEVICES");
            std::string url = base_path + "?stream=" + stream + "&consumerName=" + consumerName + "&limit=" + std::to_string(limit) + "&timeout=" + std::to_string(timeout);

            return this->httpClient_.makeGetRequest(url);
        }

        /**
         * @brief Post a device payload to the backend.
         * @param instance_id Subject instance identifier used by the backend for routing.
         * @param body JSON payload (string) to send.
         * @param content_type Content type header (e.g., "application/json; X-Version=1.0").
         * @return Response body on success; "Error: ..." on failure.
         * @endpoint POST /api/v1/devices?instanceID=
         * @pre body should be valid JSON understood by the backend.
         */
        auto postDevice(const std::string &instance_id, const std::string &body, const std::string &content_type)
        {
            MEDUSA_DEBUG("Attempting POST Request for Device");
            return this->httpClient_.makePostRequest(this->SERVICE_PATHS.at("DEVICES") + "?instanceID=" + instance_id, body, content_type);
        }

        /**
         * @brief Post a sample device payload generated by the SDK.
         * @return Response body on success; "Error: ..." on failure.
         */
        auto postSampleDevice(int key = 1)
        {
            MEDUSA_DEBUG("Injecting Sample Device");
            return this->postDevice(this->client_uuid_, MedusaClientTestMessageSource::getDeviceAt(key), "application/json; X-Version=1.0");
        }
        /******End Devices Services ********************************************/

        /******WebSocket Services***********************************************/

        /*
        Registration methods for defining Message Handlers
        */
        void onDeviceData(std::function<void(const nlohmann::json &)> cb) { devices_handler_ = std::move(cb); }
        void onTrackData(std::function<void(const nlohmann::json &)> cb) { tracks_handler_ = std::move(cb); }
        void onWsError(std::function<void(const std::string &)> cb) { ws_error_handler_ = std::move(cb); }
        void onGeneric(std::function<void(const nlohmann::json &)> cb) { generic_handler_ = std::move(cb); }

        /**
         * @brief Establish a WebSocket connection to the server using env configuration.
         * @param client_id Logical client identifier appended to the WS URL.
         * @return true if connection initiation succeeded (I/O thread started); false on setup error.
         *
         * URL constructed as: ws(s)://{API_HOST}:{PORT}/api/v1/websocket/{client_id}
         * Headers include: Authorization: Bearer {JWT_TOKEN}.
         *
         * @note If already connected, this is a no-op and returns true.
         * @warning Current WebSocket++ configuration is non-TLS; using port 443 selects "wss://" but requires TLS-enabled client configuration to work.
         */
        bool connectWebSocket(const std::string &client_id = "test-client")
        {
            bool connection_status = false;

            const std::string host = this->env_vars_["API_HOST"];
            const int port = Util::convertStringToInt(this->env_vars_["PORT"]);
            const std::string token = this->env_vars_["JWT_TOKEN"];

            const bool use_tls = (port == 443);
            const std::string scheme = use_tls ? "wss" : "ws";
            const std::string url = scheme + "://" + host + ":" + std::to_string(port) + this->SERVICE_PATHS.at("WEBSOCKET") + "/" + client_id;

            MEDUSA_INFO("Connecting WebSocket to: " + url);

            // Auth in Header
            std::map<std::string, std::string> headers{
                {"Authorization", "Bearer " + token}};

            connection_status = this->wsClient_.connect(url, headers);

            return connection_status;
        }

        /**
         * @brief Send a raw text message over the WebSocket.
         * @param text Serialized JSON or other UTF-8 string.
         * @return true if enqueued to the transport; false if not open or a send error occurred.
         * @thread_safety Safe to call from the main thread; send executes on the I/O thread internally.
         */
        bool sendMessage(const std::string &text)
        {
            return this->wsClient_.sendTextMessage(text);
        }

        /**
         * @brief Subscribe to a topic for a given consumer (idempotent).
         * @param topic Topic name as expected by the backend (e.g., "subscribe-to-tracks").
         * @param client_id Consumer client instance identifier.
         * @post Subscription is recorded and sent immediately if connected; otherwise replayed on open.
         */
        void subscribeToTopic(const std::string &topic, const std::string &client_id)
        {
            wsClient_.subscribe(topic, client_id);
        }

        /**
         * @brief Unsubscribe from a topic for a given consumer.
         * @param topic The original subscribe topic; SDK derives the corresponding unsubscribe topic.
         * @param instanceId Consumer instance identifier.
         * @post Subscription is removed from desired set and an unsubscribe frame is sent if connected.
         */
        void unsubscribeFromTopic(const std::string &topic, const std::string &instanceId)
        {
            wsClient_.unsubscribe(topic, instanceId);
        }

        /**
         * @brief Close the WebSocket gracefully if connected.
         * Initiates a close handshake and waits briefly for server acknowledgement; then stops the I/O thread.
         * Safe to call multiple times.
         */
        void closeWebSocket()
        {
            if (this->wsClient_.isConnected())
            {
                this->wsClient_.close();
            }
        }

        // WS Tracks
        /**
         * @brief Subscribe to tracks stream for the given consumer/filter.
         */
        void subscribeTracks()
        {
            subscribeToTopic(STREAM_TOPICS.at("SUBSCRIBE_TRACKS"), this->client_uuid_);
        }

        /**
         * @brief Unsubscribe from the tracks stream for the given consumer/filter.
         * @param instanceId Consumer instance identifier.
         * @post Sends (or records) an "unsubscribe-from-tracks" frame (derived from subscribe topic).
         */
        void unsubscribeTracks(const std::string &instanceId)
        {
            unsubscribeFromTopic(STREAM_TOPICS.at("SUBSCRIBE_TRACKS"), instanceId);
        }

        /**
         * @brief Send a single track payload via WS to the backend.
         * @param trackAsStr Serialized JSON array/object.
         * @param instanceId Consumer instance identifier; used to address routing.
         * @param category Category of device that detected the track (ex RADAR, EOIR, etc).
         * @note Validates/parses JSON before sending; logs on failure.
         */
        void sendTrack(const std::string &trackAsStr, const std::string &instanceId, const std::string &category)
        {
            nlohmann::json tracksJson = nlohmann::json::parse(trackAsStr);

            nlohmann::ordered_json payload;
            payload["topic"] = this->STREAM_TOPICS.at("SEND_TRACKS");
            payload["instanceId"] = instanceId;
            payload["category"] = category;
            payload["tracks"] = tracksJson;

            if (this->sendMessage(payload.dump()))
            {
                MEDUSA_INFO("[WS] Track Sent Successfully!");
            }
            else
            {
                MEDUSA_ERROR("[WS] Track Failed to Send.");
            }
        }

        /**
         * @brief Send a randomly chosen sample track over the WebSocket.
         * @post Pulls a sample from MedusaClientTestMessageSource and invokes sendTrack().
         */
        void sendSampleTrack()
        {
            std::string track = MedusaClientTestMessageSource::getTrackAt(1);
            const std::string consumer = this->client_uuid_;
            const std::string category = this->env_vars_["SAMPLE_CATEGORY"];

            this->sendTrack(track, consumer, category);
        }

        /**
         * @brief Connect and subscribe to receive track messages, registering callbacks.
         * @param client_id Logical client identifier used in the WS URL.
         * @param tracksSubjectFilter Subject filter for track messages (e.g., "medusa.omni.track.>").
         * @param onTracks Callback invoked for track payloads (runs on I/O thread).
         * @param onError Callback invoked for WS transport/parse errors (runs on I/O thread).
         * @return true if connection was initiated (or already open) and subscription requested; false if connect failed early.
         * @post Handlers are registered before connecting; subsequent frames are dispatched to onTracks/onError.
         */
        bool receiveTracksViaWebSocket(const std::string &client_id,
                                       const std::string &tracksSubjectFilter,
                                       std::function<void(const nlohmann::json &)> onTracks,
                                       std::function<void(const std::string &)> onError)
        {
            // Register handlers in the SDK; dispatcher will invoke them.
            onTrackData(std::move(onTracks));
            onWsError(std::move(onError));

            // Connect first
            // If there's already a connection, the call below should return true without re-establishing the connection.
            bool ok = connectWebSocket(client_id);
            if (!ok)
            {
                MEDUSA_ERROR("[WS] WebSocket connect failed");
                return false;
            }

            // Then subscribe to listen for tracks (idempotent client side)
            subscribeTracks();
            return true;
        }

        // WS Devices
        /**
         * @brief Subscribe to the devices stream for the given consumer/filter.
         * @param consumer Subject filter or consumer identifier.
         * @post Sends (or records) a "subscribe-to-device" frame.
         */
        void subscribeDevices()
        {
            subscribeToTopic(STREAM_TOPICS.at("SUBSCRIBE_DEVICES"), this->client_uuid_);
        }

        /**
         * @brief Unsubscribe from the devices stream for the given consumer/filter.
         * @param instanceId Consumer instance identifier.
         * @post Sends (or records) an "unsubscribe-from-devices" frame (derived from subscribe topic).
         */
        void unsubscribeDevices(const std::string &instanceId)
        {
            unsubscribeFromTopic(STREAM_TOPICS.at("SUBSCRIBE_DEVICES"), instanceId);
        }

        /**
         * @brief Send a device payload over the WebSocket.
         * @param deviceAsStr Serialized JSON payload (string) for one or more devices.
         * @param instanceId Consumer instance identifier for routing.
         * @post Parses JSON and sends a frame with topic "send-devices" and key "devices"; logs success/failure.
         * @throws None; parse/transport errors are logged and routed to ws_error_handler_ if set.
         */
        void sendDevice(const std::string &deviceAsStr, const std::string &instanceId)
        {
            nlohmann::json devicesJson = nlohmann::json::parse(deviceAsStr);
            const auto payload = buildWsMessage(STREAM_TOPICS.at("SEND_DEVICES"), instanceId, "devices", devicesJson);

            if (this->sendMessage(payload))
            {
                MEDUSA_INFO("[WS] Device Sent Successfully!");
            }
            else
            {
                MEDUSA_ERROR("[WS] Device Failed to Send.");
            }
        }

        /**
         * @brief Send a randomly chosen sample device over the WebSocket.
         * @post Pulls a sample from MedusaClientTestMessageSource and invokes sendDevice().
         */
        void sendSampleDevice()
        {
            std::string device = MedusaClientTestMessageSource::getDeviceAt(1);
            this->sendDevice(device, this->client_uuid_);
        }

        /**
         * @brief Connect and subscribe to receive device messages, registering callbacks.
         * @param client_id Logical client identifier used in the WS URL.
         * @param deviceSubjectFilter Subject filter for device messages (e.g., "medusa.management.heartbeat.ui.*").
         * @param onDevice Callback invoked for device payloads (runs on I/O thread).
         * @param onError Callback invoked for WS transport/parse errors (runs on I/O thread).
         * @return true if connection was initiated (or already open) and subscription requested; false if connect failed early.
         * @post Handlers are registered before connecting; subsequent frames are dispatched to onDevice/onError.
         */
        bool receiveDevicesViaWebSocket(const std::string &client_id,
                                        const std::string &deviceSubjectFilter,
                                        std::function<void(const nlohmann::json &)> onDevice,
                                        std::function<void(const std::string &)> onError)
        {
            // Register handlers in the SDK; dispatcher will invoke them.
            onDeviceData(std::move(onDevice));
            onWsError(std::move(onError));

            // Connect first
            // If there's already a connection, the call below should return true without re-establishing the connection.
            bool ok = connectWebSocket(client_id);
            if (!ok)
            {
                MEDUSA_ERROR("[WS] WebSocket connect failed");
                return false;
            }

            // Then subscribe to listen for devices (idempotent client side)
            subscribeDevices();
            return true;
        }

        // WS-Commands

        /******End WebSocket Services***********************************************/
    };
}
#endif // MEDUSACLIENTLIBRARY_HPP