import tkinter as tk, sys
root=tk.Tk()
root.title(sys.argv[2])
root.overrideredirect(True)
root.attributes('-topmost',True)
root.attributes('-alpha',int(sys.argv[1])/100)
src=tk.PhotoImage(data=sys.stdin.buffer.read(),format="png")
label=tk.Label(root,bd=0,bg='white')
label.pack()
level=1
def zoom(delta):
    global level
    level=max(-7,min(4,level+delta))
    if level==0: level=1 if delta>0 else -1
    if level>1 and src.width()*src.height()*level**2>25000000:
        level-=1
    label.image=src.zoom(level) if level>0 else src.subsample(1-level)
    label.configure(image=label.image)
zoom(0)
def start(e): root.anchor=(e.x,e.y)
def move(e): root.geometry('+%d+%d'%(e.x_root-root.anchor[0],e.y_root-root.anchor[1]))
root.bind('<Button-1>',start)
root.bind('<B1-Motion>',move)
root.bind('<Button-4>',lambda e:zoom(1))
root.bind('<Button-5>',lambda e:zoom(-1))
for key in ('<Escape>','<Button-3>','<Double-Button-1>'):
    root.bind(key,lambda e:root.destroy())
root.focus_force()
root.mainloop()
