/**
 * @file client_example_main.cpp
 * @brief Showcase Application for the Medusa 3 Client SDK (Example OEM Client).
 *
 * Provides a REPL with commands that exercise the SDK:
 *  - help: Lists available commands.
 *  - showcase: Runs an end-to-end demo (REST + WebSocket) with sample tracks/devices.
 *  - health: Prints system health and consumer diagnostics.
 *  - tracks/devices: Posts sample payloads and queries consumers via REST.
 *  - stream: Placeholder for future streaming demo (duration + topic).
 *
 * Dependencies:
 *  - MedusaClientLibrary.hpp for SDK classes and helpers.
 *  - Standard C++ libraries for I/O, threading, and containers.
 *
 * Threading model:
 *  - The REPL and handlers run on the main thread.
 *  - WebSocket callbacks (registered via MedusaServices) execute on the WS I/O thread; these should be kept lightweight.
 *
 * Error handling:
 *  - REST calls return strings; callers should check for "Error:" prefixes before parsing JSON.
 *  - WS errors are reported via callbacks; this demo logs them to stderr.
 *
 * Usage:
 *  - Build and run; type commands at the prompt (e.g., "showcase", "health", "tracks 3").
 *  - Type "exit" or "quit" to terminate; the program attempts graceful shutdown of WS connections.
 */

#include "MedusaClientLibrary.hpp"
#include "version.hpp"

#include <iostream>
#include <sstream>
#include <map>
#include <string>
#include <vector>
#include <thread>
#include <chrono>
#include <cctype>
#include <algorithm>

/**
 * @brief Print help text listing available REPL commands.
 * @param args Parsed tokens from the REPL input (unused here; kept for uniform handler signature).
 * @param service Reference to MedusaServices; unused in this handler.
 *
 * @note This function is non-blocking and prints to stdout only.
 */
void handleHelp(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  std::cout << "Available Commands: " << std::endl;
  std::cout << "  help                                             -- Displays this Help Message which describes available commands." << std::endl;
  std::cout << "  showcase                                         -- Runs through an automated showcase of operations to demonstrate features with sample data." << std::endl;
  std::cout << "  health                                           -- Displays Health Metrics of Client Manager Connection and NATS." << std::endl;
  std::cout << "  tracks [index]                                   -- Sends a sample track associated to the given index (optional, default is 1) via Http and gets them from created Consumers." << std::endl;
  std::cout << "  devices [index]                                  -- Sends a sample device associated to the given index (optional, default is 1) via Http and gets them from created Consumers." << std::endl;
  std::cout << "  commands [index]                                 -- Not Yet Implemented." << std::endl;
  std::cout << "  consumers [is_durable]                           -- Creates an ephermeral or durable (optional, default is true) Sample Consumer given a 'true' or 'false' value via Http and gets the data sample data posted into it." << std::endl;
  std::cout << "  stream [topic1] [topic2] ... [duration]          -- Establishes Streams against one or more valid Topics (tracks, devices) for a specified amount of time. If duration is 0 or less it will run indefinitely." << std::endl;
  std::cout << "  exit (or quit)                                   -- Gracefully exits the program and terminates all active processes and connections." << std::endl;
}

/**
 * @brief Handler for the 'health' command: retrieves and prints system health and consumer status.
 * @param args Parsed REPL tokens (unused).
 * @param service MedusaServices instance used to invoke REST methods.
 *
 * Flow:
 *  - Calls getHealth() and logs the raw JSON or error string.
 *  - Parses health JSON into a HealthStatus and prints key fields.
 *  - Fetches and prints durable consumer health and metrics for a sample consumer.
 *
 * @note REST calls are synchronous and may block briefly depending on timeouts.
 * @warning If NATS is down, the demo logs a warning; recovery actions are left to the caller.
 */
void handleHealth(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  // Retrieve raw health payload or "Error: ..." on failure.
  std::cout << "USING SDK REST - GET HEALTH: " << service.getHealth() << std::endl;

  // Parse health into a typed struct for safer access.
  auto health = service.parseHealth(service.getHealth());

  std::cout << "Health Status: " << health.status << std::endl;
  std::cout << "NATS Connected? " << std::boolalpha << health.nats_connected << std::endl;

  if (!health.nats_connected)
  {
    std::cerr << "NATS is down! Take action ..." << std::endl;
  }

  // Print sample consumer diagnostics (stream/name chosen for demo purposes).
  std::cout << "Consumer Health: " << service.getConsumerHealth("medusa", "my-test-dur-consumer") << std::endl;
  std::cout << "Consumer Metrics: " << service.getConsumerMetrics("medusa", "my-test-dur-consumer") << std::endl;
}

/**
 * @brief Handler for the 'tracks' command:  posts given sample device via Http POST (REST).
 * @param args ["tracks", optional index]; when provided, optional index is parsed as integer. Defaults to 1.
 * @param service MedusaServices instance used to perform operations.
 *
 * Behavior:
 *  - Posts sample track payloads (default 1), spaced 1 second apart.
 *
 * @note Uses Util::convertStringToInt; invalid values default to 0, in which case no posts occur.
 * @warning Posting payloads and creating consumers modifies backend state; use test streams.
 */
void handleTracks(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  int attempts = 2;
  int index = 1;

  // Validate argument count; usage requires at most one optional integer argument.
  if (args.size() > 2)
  {
    std::cout << "Usage: tracks <index> - integer value representing the associated index or key of the sample track data to be sent.\n";
    return;
  }
  else if (args.size() == 2)
  {
    index = MedusaClientLibrary::Util::convertStringToInt(args[1]);
    if (index > 4)
    {
      std::cout << "Provided Index Out of Bounds. Must be between 1 - 4." << std::endl;
      return;
    }
  }

  // Post sample track(s) with a brief delay.
  for (int i = 0; i < attempts; i++)
  {
    std::cout << "HTTP - POSTING SAMPLE TRACK " + std::to_string(index) + " ATTEMPT " + std::to_string(i + 1) + " -> " << service.postSampleTrack(index) << std::endl;
    std::this_thread::sleep_for(std::chrono::seconds(1));
  }
}

/**
 * @brief Handler for the 'devices' command: posts given sample device via Http POST (REST).
 * @param args ["devices", optional index]; when provided, optional index is parsed as integer. Defaults to 1.
 * @param service MedusaServices instance used to perform operations.
 *
 * Behavior:
 *  - Posts sample device payloads (default 1), spaced 1 second apart.
 *
 * @note Uses Util::convert_string_to_int; invalid values default to 0, in which case no posts occur.
 * @warning Posting payloads modifies backend state; use test streams/devices.
 */
void handleDevices(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  int attempts = 2;
  int index = 1;

  // Validate argument count; usage requires at most one optional integer argument.
  if (args.size() > 2)
  {
    std::cout << "Usage: devices <index> - integer value representing the associated index or key of the sample device data to be sent.\n";
    return;
  }
  else if (args.size() == 2)
  {
    index = MedusaClientLibrary::Util::convertStringToInt(args[1]);
    if (index > 4)
    {
      std::cout << "Provided Index Out of Bounds. Must be between 1 - 4." << std::endl;
      return;
    }
  }

  // Post sample devices with a brief delay.
  for (int i = 0; i < attempts; i++)
  {
    std::cout << "HTTP - POSTING SAMPLE DEVICE " + std::to_string(index) + " ATTEMPT " + std::to_string(i + 1) + " -> " << service.postSampleDevice(index) << std::endl;
    std::this_thread::sleep_for(std::chrono::seconds(1));
  }
}

/**
 * @brief Handler for the 'commands' command:
 * @param args ["commands", ]; when provided,
 * @param service MedusaServices instance used to perform operations.
 *
 * Behavior:
 *  - TO BE IMPLEMENTED
 *
 * @note Uses Util::convert_string_to_int; invalid values default to 0, in which case no posts occur.
 * @warning Posting payloads modifies backend state; use test streams/devices.
 */
void handleCommands(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  std::cout << "COMMANDS - NOT IMPLEMENTED YET" << std::endl;
}

/**
 * @brief Handler for the 'consumers' command: creates and retrieves sample consumers and data via REST.
 * @param args ["consumers", is_durable]; when provided, is_durable is parsed as a boolean.
 * @param service MedusaServices instance used to perform operations.
 *
 * Behavior:
 *  - Posts 'max' sample device payloads (default 2), spaced 1 second apart.
 *  - Does not create/query consumers here; focuses on POST demonstration.
 *
 * @note Uses Util::convert_string_to_int; invalid values default to 0, in which case no posts occur.
 * @warning Posting payloads modifies backend state; use test streams/devices.
 */
void handleConsumers(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  bool is_durable = true;
  std::string sample_guid = service.getUUID();
  std::string sample_subject_filter = "medusa.omni.track.ui.ew.*";

  // Validate argument count; usage requires at most one optional integer argument.
  if (args.size() > 2)
  {
    std::cout << "Usage: consumers <is_durable> - boolean value to determine if consumer is durable or ephemeral.\n";
    return;
  }
  else if (args.size() == 2)
  {
    is_durable = MedusaClientLibrary::Util::convertStringToBool(args[1]);
  }

  std::cout << "Creating Consumers ... " << std::endl;

  // Create durable and ephemeral consumers for a known subject filter.
  service.createConsumer("medusa", sample_guid, sample_subject_filter, is_durable);

  // Query both consumer types; print results for verification.
  if (is_durable)
  {
    std::cout << "HTTP - GET DURABLE CONSUMER TRACKS: " << service.getDurableTracks("medusa", sample_guid) << std::endl;
  }
  else
  {
    std::cout << "HTTP - GET EPHEMERAL CONSUMER TRACKS: " << service.getEphemeralTracks(sample_subject_filter) << std::endl;
  }
}

/**
 * @brief Handler for the 'stream' command: placeholder for future configurable streaming demo.
 * @param args Expected to include topic and optional duration; not yet implemented.
 * @param service MedusaServices instance for WS streaming when implemented.
 *
 * @todo Implement configurable streaming with topic + duration:
 *       - Connect WS, subscribe to a single topic, run for N seconds.
 *       - Provide graceful cancellation and cleanup.
 */
void handleStream(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  int stream_duration = 10;
  int listen_duration = 10;
  std::string client_id = service.getUUID();

  // Known topics (easy to extend later)
  const std::set<std::string> knownTopics = {"tracks", "devices"};

  // Parse the input:
  // - If only "stream" is provided, default to ["tracks"] and duration=10.
  // - Otherwise, interpret the last token as duration if numeric.
  // - Everything between token 1 and token N-1 (if the last is duration) are topics.
  // - With two tokens (e.g., "stream 5" or "stream tracks"), attempt to infer appropriately.
  std::vector<std::string> topics;

  if (args.size() == 1)
  {
    topics = {"tracks"};
    stream_duration = 10;
  }
  else
  {
    const std::string last = args.back();
    const bool lastIsDuration = MedusaClientLibrary::Util::isNumeric(last);

    if (lastIsDuration)
    {
      stream_duration = MedusaClientLibrary::Util::convertStringToInt(last);
      // Collect topics from args[1..args.size()-2]
      for (size_t i = 1; i + 1 < args.size(); ++i)
      {
        topics.push_back(args[i]);
      }
      // Fallback to default topics if none provided
      if (topics.empty())
      {
        topics = {"tracks"};
      }
    }
    else
    {
      // No numeric duration detected; treat all as topics and use default duration
      for (size_t i = 1; i < args.size(); ++i)
      {
        topics.push_back(args[i]);
      }
      if (topics.empty())
      {
        topics = {"tracks"};
      }
      stream_duration = 10;
    }
  }

  // Validate topics: any unrecognized topic prints an error and aborts the command.
  for (const auto &t : topics)
  {
    if (!knownTopics.count(t))
    {
      std::cout << "Invalid topic: " << t << "! Options are (case sensitive): tracks, devices.\n";
      return;
    }
  }

  // Display intent
  std::cout << "Attempting to Subscribe to";
  for (size_t i = 0; i < topics.size(); ++i)
  {
    std::cout << " " << topics[i];
  }
  std::cout << " topic(s) for a Duration of " << stream_duration << " seconds... \n";

  // Define callbacks for receiving messages
  auto trackCallback = [](const nlohmann::json &tracksJson)
  {
    try
    {
      std::cout << "[Callback: Tracks] Received payload: " << tracksJson.dump() << std::endl;
    }
    catch (const std::exception &ex)
    {
      std::cerr << "[Callback: Tracks] Error handling payload: " << ex.what() << std::endl;
    }
  };

  auto deviceCallback = [](const nlohmann::json &devicesJson)
  {
    try
    {
      std::cout << "[Callback: Devices] Received payload: " << devicesJson.dump() << std::endl;
    }
    catch (const std::exception &ex)
    {
      std::cerr << "[Callback: Devices] Error handling payload: " << ex.what() << std::endl;
    }
  };

  auto errorCallback = [](const std::string &err)
  {
    try
    {
      std::cerr << "[Callback: Error] " << err << std::endl;
    }
    catch (const std::exception &ex)
    {
      std::cerr << "[Callback: Error] Exception while logging error: " << ex.what() << std::endl;
    }
  };

  // Register callbacks with the SDK dispatcher
  service.onTrackData(trackCallback);
  service.onDeviceData(deviceCallback);
  service.onWsError(errorCallback);

  // Catch generic frames
  service.onGeneric([](const nlohmann::json &anyFrame)
                    {
    try {
      std::cout << "[Callback: Generic] Frame: " << anyFrame.dump() << std::endl;
    } catch (const std::exception &ex) {
      std::cerr << "[Callback: Generic] Error handling frame: " << ex.what() << std::endl;
    } });

  // Connect WS
  std::cout << " ESTABLISHING WEB SOCKET CONNECTION " << std::endl;
  bool ok = service.connectWebSocket(client_id);
  if (!ok)
  {
    std::cerr << "WS Connect Failed!" << std::endl;
    return;
  }

  // Allow time for connection setup
  std::this_thread::sleep_for(std::chrono::seconds(2));

  // Subscribe to all requested topics
  for (const auto &t : topics)
  {
    if (t == "tracks")
    {
      service.subscribeTracks();
    }
    else if (t == "devices")
    {
      service.subscribeDevices();
    }
  }

  // For each topic, run the "send sample messages for duration" block concurrently.
  // This preserves the behavior of the prior per-topic if blocks, but allows multiple topics.
  const auto send_duration = std::chrono::seconds(stream_duration);
  const auto send_interval = std::chrono::seconds(2);

  std::vector<std::thread> workers;
  workers.reserve(topics.size());

  for (const auto &t : topics)
  {
    workers.emplace_back([t, &service, client_id, send_duration, send_interval]()
                         {
      auto start = std::chrono::steady_clock::now();
      while (std::chrono::steady_clock::now() - start < send_duration) {
        try {
          if (t == "tracks") {
            // Matches previous behavior: sendSampleTrack
            service.sendSampleTrack();
          } else if (t == "devices") {
            // Matches previous behavior: sendSampleDevice
            service.sendSampleDevice();
          }
        } catch (const std::exception &ex) {
          std::cerr << "[Sender:" << t << "] Error sending sample: " << ex.what() << std::endl;
        }
        std::this_thread::sleep_for(send_interval);
      } });
  }

  // Wait for all senders to complete
  for (auto &th : workers)
  {
    if (th.joinable())
    {
      th.join();
    }
  }

  // Listen (receive) for +5 seconds beyond duration, as before
  std::cout << "[WS] Listening for " << listen_duration << " seconds ..." << std::endl;
  std::this_thread::sleep_for(std::chrono::seconds(listen_duration));

  // Unsubscribe from all topics that were subscribed
  for (const auto &t : topics)
  {
    if (t == "tracks")
    {
      service.unsubscribeTracks(client_id);
    }
    else if (t == "devices")
    {
      service.unsubscribeDevices(client_id);
    }
  }

  // Close the socket gracefully
  service.closeWebSocket();
}

/**
 * @brief Handler for the 'showcase' command: orchestrates REST and WS operations end-to-end.
 * @param args Parsed REPL tokens (unused).
 * @param service MedusaServices instance used to perform operations.
 *
 * Flow:
 *  1) REST: health, tracks (post), consumers (post + query), devices (post).
 *  2) WS: register callbacks, connect, subscribe to tracks/devices filters.
 *  3) WS: send sample tracks/devices for 10 seconds each, then listen for 15 seconds.
 *  4) WS: unsubscribe and close gracefully.
 *
 * Threading:
 *  - Callbacks run on the WS I/O thread; they catch exceptions internally and log errors.
 *
 * @note Sleeps are used to stage operations for demonstration; production code should prefer event-driven flows.
 */
void handleShowcase(const std::vector<std::string> &args, MedusaClientLibrary::MedusaServices &service)
{
  //-------------------------
  // REST CALLS - HTTPS
  //-------------------------
  handleHealth(args, service);
  handleTracks(args, service);
  handleDevices(args, service);
  handleConsumers(args, service);
  handleCommands(args, service);

  //-------------------------
  // WEBSOCKETS - WSS
  //-------------------------
  const std::string client_id = "test-client";
  const std::string duration = "30";

  std::vector<std::string> tracks_stream_args = {"stream", "tracks", duration};
  std::vector<std::string> devices_stream_args = {"stream", "devices", duration};

  handleStream(tracks_stream_args, service);
  handleStream(devices_stream_args, service);

  std::cout << "Showcase Fin. (for now)." << std::endl;
}

/**
 * @brief Tokenize a command line into space-separated arguments.
 * @param input Raw input line from std::getline.
 * @return Vector of tokens split by whitespace.
 */
std::vector<std::string> parseCommand(const std::string &input)
{
  std::vector<std::string> tokens;
  std::stringstream ss(input);
  std::string word;
  while (ss >> word)
  {
    tokens.push_back(word);
  }
  return tokens;
}

/**
 * @brief Entry point: initializes the SDK services, sets up the REPL, and dispatches commands.
 * @return 0 on normal termination.
 *
 * Flow:
 *  - Prints a banner and command list hint.
 *  - Constructs MedusaServices (loads .env, configures HTTP headers, installs WS dispatch).
 *  - Builds a map of commands to handlers for simple dispatch.
 *  - REPL loop: read line, parse tokens, route to handlers; "exit"/"quit" or EOF terminates.
 *
 * Error handling:
 *  - Handler exceptions are caught and logged without terminating the REPL.
 *  - If std::getline fails (EOF), exits gracefully.
 *
 * @note The REPL runs on the main thread. WS callbacks invoked by MedusaServices run on the WS I/O thread.
 */
int main()
{
  std::cout << "\n-- MEDUSA 3 DEMO OEM CLIENT --" << std::endl;
  std::cout << "-  Uses Medusa3 C++ Client SDK to Integrate with Client Manager -\n";
  std::cout << "-  Version: " << MedusaClientLibrary::get_version_dynamic() << std::endl;

  // A map to associate command strings with their handler functions
  std::map<std::string, std::function<void(const std::vector<std::string> &, MedusaClientLibrary::MedusaServices &)>> commands;
  commands["help"] = handleHelp;
  commands["showcase"] = handleShowcase;
  commands["health"] = handleHealth;
  commands["tracks"] = handleTracks;
  commands["devices"] = handleDevices;
  commands["consumers"] = handleConsumers;
  commands["commands"] = handleCommands;
  commands["stream"] = handleStream;

  // SDK Setup - Instantiate Main Service for Medusa
  MedusaClientLibrary::MedusaServices service;

  std::cout << "\n-  Starting REPL ... (Type 'help' for available commands) -\n"
            << std::endl;
  std::string input;

  while (true)
  {
    std::cout << "->> ";
    // Exit on EOF or explicit "exit"/"quit".
    if (!std::getline(std::cin, input) || input == "exit" || input == "quit")
    {
      std::cout << "- Exiting M3 Client REPL -\n";
      break;
    }

    std::vector<std::string> args = parseCommand(input);

    if (args.empty())
    {
      continue; // Ignore empty input lines.
    }

    std::string command = args[0];

    if (commands.count(command))
    {
      try
      {
        // Execute Given Command with args
        commands[command](args, service);
      }
      catch (const std::exception &e)
      {
        // Keep the REPL alive - log and continue.
        std::cerr << "ERROR CAUGHT --> " << e.what() << std::endl;
      }
    }
    else
    {
      std::cout << "Unknown command: " << command << ". Type 'help' for options.\n";
    }
  }

  return 0;
}