# my-plugin

A plugin for Nesso. Nesso explains itself in the terminal, always for the version installed here:

- `nesso help plugin` says how the work goes, and `nesso plugin spec` is the whole API: read it before changing the code.
- `nesso plugin test .` runs the scenes in `scenes/`: do it after every change, and add a scene for each new thing the plugin does. With `--images DIR` it also saves what they show: look at it.
- Never try the plugin with `nesso` commands that change the document: that is the person's own.
