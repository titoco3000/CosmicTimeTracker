# Cosmic Time Tracker

The cosmic desktop features 'applets' - small widgets on the taskbar. Our plan is to create one that tracks time spent on tasks. 


## Internal behaviour: 

One single JSON file for both configs and tracking:

{
    tasks: {
        id1: {
            name: "work",
            mainMetric: "day",
            totals: { # total seconds
                day: 1000,
                week: 1200,
                month: 2200,
                year: 13200,
                dawnOfTime: 313200
            },
            lastStop: 12250,
            tracking: 12300, # datetime of last time user started tracking this one, or 0 if not tracking
        },
        id2: {
            name: "side project",
            mainMetric: "week",
            totals: {
                day: 100,
                week: 200,
                month: 1200,
                year: 1200,
                dawnOfTime: 1200
            },
            tracking: 0, 
        },
    },
    ...other configs
}

StartTracking(taskID) -> set tasks.taskID.tracking to current time. If since the lastStop there was a new day start (midnight passed by), reset the day counter; if there was a sunday midnight, reset weekly; and so on.

StopTracking(taskID) -> Set tasks.taskID.lastStop to current time; add tasks.taskID.lastStop - tasks.taskID.tracking to the totals; set tasks.taskID.tracking to zero. Do the same conditional totals reset as StartTracking.


## UX

The applet appears as a clock icon. Clicking on it opens a small panel.

For each configured task, there is a row with. If beeing tracked, there is a large timer with the time since the tracking start. Then, a smaller one with the total mainMetric: "13h12min this week". Lastly, a button for play/pause. While the panel is open, its timers update once per second (if tracking).

Underneath all configured tasks, there is a button for "more". Clicking on it opens a window that lets me add, remove or edit tasks, or view their totals.

