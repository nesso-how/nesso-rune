# my-plugin

A plugin for Nesso. Nesso explains itself in the terminal, always for the version installed here:

- `nesso help plugin` says how the work goes, and `nesso plugin spec` is the whole API: read it before changing the code.
- `nesso plugin test .` runs the scenes in `scenes/`: do it after every change, and add a scene for each new thing the plugin does. With `--images DIR` it also saves what they show: look at it.
- `nesso plugin dev . --as NAME` loads it in the Nesso that is open, for the person to try: do it when they want to, and again after each change that passes the tests. The first time, Nesso asks them.
- Never try the plugin yourself with `nesso` commands that change the document: that is the person's own.
