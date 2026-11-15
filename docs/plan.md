# Goal
Create a game to test and develop Rust knowledge/skill

# Summary
A multiplayer game where you control a cell that can eat food and other cells.

# Requirements
- There should be multiple game instances able to run at once.
- There can be human players as well as bot players
- Humans connect through a webapp. They will replace bots as they join in.
- When a human leaves, they will be taken over by a bot as well.
- Bots will help populate the games so that they don't feel empty
- Can make human only games, but won't be the default
- Bots can be run at several different levels (Server or Browser, Can add latency (for server testing), Can run swarms for load testing)
- quick join should just jump into a game
- Can make a lobby to invite a group of friends to (and make open or private)

# Build targets
- Webapp portal
- Server
- Swarm load test

